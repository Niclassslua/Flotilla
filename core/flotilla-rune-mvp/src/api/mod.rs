use std::{collections::{HashMap, HashSet}, path::PathBuf, sync::mpsc::{self, Receiver, Sender}, thread, time::{Duration, Instant}};
use flotilla_core::{
    domain::{AgentKind, SessionMode, SessionStatus},
    runtime::{path::locate_executable_in, tmux::{tmux_capture_pane, tmux_dead_pane_exit, tmux_list_sessions, tmux_session_name, TmuxConfig, TmuxPaneExit, TmuxServerLifetime}},
    session::lifecycle::{CreateSessionInput, LifecycleEvent, SessionEngine, SessionRuntimeConfig},
    store::CoreSessionRecord,
};

#[derive(Debug)]
pub enum Request {
    Create { directory: String, goal: String },
    Reattach { id: String },
    Restart { id: String, fresh: bool },
    Delete { id: String, remove_worktree: bool },
    Capture { id: String },
}

#[derive(Debug)]
pub enum Action { Create, Reattach, Restart, Delete, Capture }

pub enum Update {
    Ready { sessions: Vec<CoreSessionRecord>, live: HashSet<String> },
    Fatal(String),
    Batch { action: Option<Action>, events: Vec<LifecycleEvent>, sessions: Vec<CoreSessionRecord>, live: HashSet<String> },
}

pub struct SessionService {
    requests: Sender<Request>,
    pub updates: Receiver<Update>,
    pub tmux: TmuxConfig,
    pub tmux_executable: String,
}

fn profile_config() -> SessionRuntimeConfig {
    let root = std::env::var_os("FLOTILLA_RUNE_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
            .join("flotilla-rune")
    });
    let mut config = SessionRuntimeConfig::memory_default(&root);
    config.db_path = root.join("sessions.sqlite").to_string_lossy().into_owned();
    config.tmux = Some(TmuxConfig {
        socket_name: std::env::var("FLOTILLA_RUNE_TMUX_SOCKET").unwrap_or_else(|_| "flotilla-rune".into()),
        support_dir: root.to_string_lossy().into_owned(), lifetime: TmuxServerLifetime::Daemon,
        fallback_if_unavailable: false, tmux_tmp_dir: None,
    });
    config.tmux_executable = Some("tmux".into());
    config.host_bundle_identifier = None;
    config
}

impl SessionService {
    pub fn start() -> Self {
        Self::start_with_config(profile_config())
    }

    pub fn start_with_config(config: SessionRuntimeConfig) -> Self {
        let tmux = config.tmux.clone().unwrap_or_else(|| TmuxConfig {
            socket_name: "flotilla-rune".into(),
            support_dir: config.support_dir.clone(),
            lifetime: TmuxServerLifetime::Daemon,
            fallback_if_unavailable: false,
            tmux_tmp_dir: None,
        });
        let tmux_executable = config.tmux_executable.clone().unwrap_or_else(|| "tmux".into());
        let (request_tx, request_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        thread::Builder::new().name("rune-session-worker".into()).spawn(move || {
            if let Err(error) = std::fs::create_dir_all(&config.support_dir) {
                let _ = update_tx.send(Update::Fatal(format!("Cannot create {}: {error}", config.support_dir)));
                return;
            }
            let mut engine = match SessionEngine::open(config) {
                Ok(engine) => engine,
                Err(error) => { let _ = update_tx.send(Update::Fatal(format!("Cannot open session storage: {error}"))); return; }
            };
            let mut monitored = HashSet::new();
            let mut started = HashMap::new();
            let names = match (&engine.config.tmux, &engine.config.tmux_executable) {
                (Some(config), Some(exe)) => tmux_list_sessions(exe.clone(), config.clone()),
                _ => Vec::new(),
            };
            let mut startup_events = Vec::new();
            for session in engine.all_sessions() {
                if session.is_unreadable || !names.contains(&tmux_session_name(session.id.clone())) { continue; }
                if let (Some(config), Some(exe)) = (&engine.config.tmux, &engine.config.tmux_executable) {
                    let name = tmux_session_name(session.id.clone());
                    if let Some(exit) = tmux_dead_pane_exit(exe.clone(), config.clone(), name.clone()) {
                        let screen = tmux_capture_pane(exe.clone(), config.clone(), name);
                        let code = match exit { TmuxPaneExit::Status { code } => code, TmuxPaneExit::Signal { .. } => 128 };
                        startup_events.extend(engine.handle_process_exit(&session.id, code, screen));
                        continue;
                    }
                }
                let events = engine.reattach_live_session(&session.id);
                if events.iter().any(|e| matches!(e, LifecycleEvent::SessionRestored { reattached: true, .. })) {
                    monitored.insert(session.id);
                } else { startup_events.extend(events); }
            }
            let _ = update_tx.send(Update::Ready { sessions: engine.all_sessions(), live: monitored.clone() });
            if !startup_events.is_empty() {
                let _ = update_tx.send(Update::Batch { action: None, events: startup_events, sessions: engine.all_sessions(), live: monitored.clone() });
            }
            let mut next_poll = Instant::now();
            let mut next_metadata = Instant::now();
            loop {
                match request_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(request) => {
                        let (action, events) = handle_request(&mut engine, request, &mut monitored, &mut started);
                        if update_tx.send(Update::Batch { action: Some(action), events, sessions: engine.all_sessions(), live: monitored.clone() }).is_err() { break; }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if Instant::now() >= next_poll {
                    let discover = Instant::now() >= next_metadata;
                    let mut events = Vec::new();
                    for id in monitored.clone() {
                        let (Some(config), Some(exe)) = (&engine.config.tmux, &engine.config.tmux_executable) else { continue };
                        let name = tmux_session_name(id.clone());
                        if let Some(exit) = tmux_dead_pane_exit(exe.clone(), config.clone(), name.clone()) {
                            let screen = tmux_capture_pane(exe.clone(), config.clone(), name);
                            let code = match exit { TmuxPaneExit::Status { code } => code, TmuxPaneExit::Signal { .. } => 128 };
                            events.extend(engine.handle_process_exit(&id, code, screen));
                            if started.remove(&id).is_some_and(|until| Instant::now() < until) && code == 0 {
                                events.push(engine.transition_direct(&id, SessionStatus::Crashed));
                            }
                            events.push(LifecycleEvent::OperationFailed { operation: "agent_exit".into(), session_id: Some(id.clone()), message: format!("Agent exited with status {code}") });
                            monitored.remove(&id);
                            continue;
                        }
                        events.extend(engine.poll_hooks(&id));
                        events.extend(engine.poll_screen(&id));
                        if discover {
                            let home = engine.config.base_environment.get("HOME").cloned().or_else(|| std::env::var("HOME").ok());
                            events.extend(engine.discover_metadata(&id, home, None, false));
                        }
                    }
                    if discover { next_metadata = Instant::now() + Duration::from_secs(5); }
                    if !events.is_empty() && update_tx.send(Update::Batch { action: None, events, sessions: engine.all_sessions(), live: monitored.clone() }).is_err() { break; }
                    next_poll = Instant::now() + Duration::from_millis(500);
                }
            }
        }).expect("spawn Rune session worker");
        Self { requests: request_tx, updates: update_rx, tmux, tmux_executable }
    }

    pub fn send(&self, request: Request) -> Result<(), String> {
        self.requests.send(request).map_err(|_| "Session worker is unavailable".into())
    }
}

fn handle_request(engine: &mut SessionEngine, request: Request, monitored: &mut HashSet<String>, started: &mut HashMap<String, Instant>) -> (Action, Vec<LifecycleEvent>) {
    match request {
        Request::Create { directory, goal } => {
            if !std::path::Path::new(&directory).is_dir() || goal.trim().is_empty() {
                return (Action::Create, vec![LifecycleEvent::OperationFailed {
                    operation: "create_session".into(), session_id: None,
                    message: "Enter an existing directory and a goal.".into(),
                }]);
            }
            let mut events = engine.create_session(CreateSessionInput { id: None, title: goal.clone(), goal, agent: AgentKind::CodexCli, model: None, effort: None, project_id: None, working_directory: directory, use_new_worktree: false, branch_name: None, starting_mode: SessionMode::Act, auto_start: false });
            if let Some(id) = events.iter().find_map(|e| match e { LifecycleEvent::SessionCreated { session } => Some(session.id.clone()), _ => None }) {
                let path = engine.config.base_environment.get("PATH").cloned().unwrap_or_else(|| std::env::var("PATH").unwrap_or_default());
                let home = engine.config.base_environment.get("HOME").cloned().unwrap_or_else(|| std::env::var("HOME").unwrap_or_default());
                let configured = engine.config.settings.agent_overrides.paths.get("codexCLI").map(String::as_str).filter(|s| !s.is_empty()).unwrap_or("codex");
                if locate_executable_in(configured, &path, &home, &[]).is_some() {
                    events.extend(engine.start_session(&id, 120, 40, false));
                } else {
                    events.push(LifecycleEvent::OperationFailed { operation: "start_session".into(), session_id: Some(id.clone()), message: "Codex executable not found".into() });
                }
                if events.iter().any(|e| matches!(e, LifecycleEvent::SessionStarted { tmux_session: Some(_), .. })) {
                    monitored.insert(id.clone()); started.insert(id, Instant::now() + Duration::from_secs(2));
                } else { events.push(engine.transition_direct(&id, SessionStatus::Crashed)); }
            }
            (Action::Create, events)
        }
        Request::Reattach { id } => {
            let events = engine.reattach_live_session(&id);
            if events.iter().any(|e| matches!(e, LifecycleEvent::SessionRestored { reattached: true, .. })) { monitored.insert(id); }
            (Action::Reattach, events)
        }
        Request::Restart { id, fresh } => {
            started.remove(&id);
            let events = engine.restart_session(&id, fresh);
            if events.iter().any(|e| matches!(e, LifecycleEvent::SessionStarted { tmux_session: Some(_), .. } | LifecycleEvent::SessionRestored { .. })) {
                monitored.insert(id.clone()); started.insert(id, Instant::now() + Duration::from_secs(2));
            } else if events.iter().any(|e| matches!(e, LifecycleEvent::StatusChanged { to: SessionStatus::Crashed, .. })) {
                monitored.remove(&id);
            }
            (Action::Restart, events)
        }
        Request::Delete { id, remove_worktree } => {
            let events = engine.delete_session(&id, Some(remove_worktree), Some(false));
            if events.iter().any(|e| matches!(e, LifecycleEvent::SessionDeleted { .. })) { monitored.remove(&id); started.remove(&id); }
            (Action::Delete, events)
        }
        Request::Capture { id } => (Action::Capture, engine.capture_scrollback(&id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flotilla_core::{
        hooks::config::hook_event_file_path,
        runtime::{locate_executable, run_command, tmux::tmux_list_sessions, CommandSpec},
    };
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Sandbox {
        root: PathBuf,
        socket: String,
        tmux_tmp: PathBuf,
    }

    impl Sandbox {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let root = PathBuf::from("/tmp").join(format!("ra-{tag}-{pid}-{n}"));
            let tmux_tmp = root.join("t");
            std::fs::create_dir_all(&tmux_tmp).unwrap();
            std::fs::create_dir_all(root.join("repo")).unwrap();
            std::fs::create_dir_all(root.join("bin")).unwrap();
            std::fs::create_dir_all(root.join("sup")).unwrap();
            Self { root, socket: format!("rt-{pid}-{n}"), tmux_tmp }
        }

        fn config(&self, codex_path: Option<&str>) -> SessionRuntimeConfig {
            let mut cfg = SessionRuntimeConfig::memory_default(&self.root.join("sup"));
            cfg.db_path = self.root.join("s.sqlite").to_string_lossy().into_owned();
            cfg.tmux = Some(TmuxConfig {
                socket_name: self.socket.clone(),
                support_dir: self.root.join("sup").to_string_lossy().into_owned(),
                lifetime: TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: Some(self.tmux_tmp.to_string_lossy().into_owned()),
            });
            cfg.tmux_executable = locate_executable("tmux".into(), None, None, vec![]);
            let mut env = std::env::vars().collect::<HashMap<String, String>>();
            env.insert("HOME".into(), self.root.to_string_lossy().into_owned());
            env.insert("PATH".into(), format!("{}:{}", self.root.join("bin").display(), std::env::var("PATH").unwrap_or_default()));
            cfg.base_environment = env;
            if let Some(p) = codex_path {
                cfg.settings.agent_overrides.paths.insert("codexCLI".into(), p.into());
            }
            cfg
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            if let Some(exe) = locate_executable("tmux".into(), None, None, vec![]) {
                let mut env = HashMap::new();
                env.insert("TMUX_TMPDIR".into(), self.tmux_tmp.to_string_lossy().into_owned());
                let _ = run_command(
                    CommandSpec {
                        executable: exe,
                        arguments: ["-L", &self.socket, "kill-server"].map(String::from).into(),
                        working_directory: None,
                        environment_overrides: env,
                        removed_environment_keys: vec![],
                        stdin: None,
                        timeout_ms: Some(2_000),
                    },
                    None,
                );
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn recv_until<F>(rx: &Receiver<Update>, timeout: Duration, mut pred: F) -> Update
    where
        F: FnMut(&Update) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            assert!(!rem.is_zero(), "timed out waiting for expected Update");
            let u = rx.recv_timeout(rem).expect("channel closed while waiting for Update");
            if pred(&u) {
                return u;
            }
        }
    }

    #[test]
    fn create_running_hook_status_reattach_restart_and_delete_lifecycle() {
        let sb = Sandbox::new("lifecycle");
        let agent = sb.root.join("bin/codex");
        let launch_count = sb.root.join("launches");
        std::fs::write(
            &agent,
            format!(
                "#!/bin/sh\nprintf 'x\\n' >> '{}'\nprintf 'ready\\n'\nif [ -n \"${{FLOTILLA_HOOK_EVENT_FILE:-}}\" ]; then\n  printf '{{\"hook_event_name\":\"Stop\",\"session_id\":\"codex-1\"}}\\n' >> \"$FLOTILLA_HOOK_EVENT_FILE\"\nfi\nsleep 30\n",
                launch_count.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();

        let cfg = sb.config(Some(agent.to_str().unwrap()));
        let tmux_cfg = cfg.tmux.clone().unwrap();
        let tmux_exe = cfg.tmux_executable.clone().unwrap();

        let svc1 = SessionService::start_with_config(cfg.clone());
        let Update::Ready { sessions, .. } = recv_until(&svc1.updates, Duration::from_secs(5), |u| matches!(u, Update::Ready { .. })) else { unreachable!() };
        assert!(sessions.is_empty());

        svc1.send(Request::Create { directory: sb.root.join("repo").to_string_lossy().into_owned(), goal: "Ship Rune".into() }).unwrap();
        let Update::Batch { events, sessions, live, .. } = recv_until(&svc1.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Create), .. })
        }) else { unreachable!() };
        let id = sessions[0].id.clone();
        assert!(events.iter().any(|e| matches!(e, LifecycleEvent::SessionStarted { tmux_session: Some(_), .. })), "events: {events:?}");
        assert!(live.contains(&id), "events: {events:?}, live: {live:?}");
        assert_eq!(sessions[0].status, Some(SessionStatus::Working));

        // Hook-driven transition to ReadyForReview while running.
        recv_until(&svc1.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: None, sessions, .. } if sessions.iter().any(|s| s.id == id && s.status == Some(SessionStatus::ReadyForReview)))
        });
        assert_eq!(std::fs::read_to_string(&launch_count).unwrap().lines().count(), 1);

        // Drop first service and reopen -> must reattach without launching a duplicate process.
        drop(svc1);
        let svc2 = SessionService::start_with_config(cfg.clone());
        let Update::Ready { sessions, live } = recv_until(&svc2.updates, Duration::from_secs(5), |u| matches!(u, Update::Ready { .. })) else { unreachable!() };
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, id);
        assert!(live.contains(&id));
        assert_eq!(std::fs::read_to_string(&launch_count).unwrap().lines().count(), 1);

        // Post-reattach hook line transitions back to Working.
        let ev_file = hook_event_file_path(id.clone(), sb.root.join("sup").to_string_lossy().into_owned());
        let mut f = std::fs::OpenOptions::new().append(true).open(&ev_file).unwrap();
        std::io::Write::write_all(&mut f, b"{\"hook_event_name\":\"UserPromptSubmit\"}\n").unwrap();
        drop(f);
        recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: None, sessions, .. } if sessions.iter().any(|s| s.id == id && s.status == Some(SessionStatus::Working)))
        });

        // Explicit restart launches a new pane and preserves ID.
        svc2.send(Request::Restart { id: id.clone(), fresh: false }).unwrap();
        let Update::Batch { sessions, live, .. } = recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Restart), .. })
        }) else { unreachable!() };
        assert!(live.contains(&id));
        assert_eq!(sessions[0].id, id);
        let deadline = Instant::now() + Duration::from_secs(3);
        while std::fs::read_to_string(&launch_count).unwrap_or_default().lines().count() < 2 {
            assert!(Instant::now() < deadline, "restarted agent did not execute");
            thread::sleep(Duration::from_millis(25));
        }

        // Explicit delete removes record and tmux pane.
        svc2.send(Request::Delete { id: id.clone(), remove_worktree: false }).unwrap();
        let Update::Batch { events, sessions, live, .. } = recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Delete), .. })
        }) else { unreachable!() };
        assert!(events.iter().any(|e| matches!(e, LifecycleEvent::SessionDeleted { session_id } if session_id == &id)));
        assert!(sessions.is_empty());
        assert!(!live.contains(&id));
        assert!(!tmux_list_sessions(tmux_exe, tmux_cfg).contains(&tmux_session_name(id)));
    }

    #[test]
    fn missing_binary_and_unavailable_tmux_report_errors_without_losing_unrelated_sessions() {
        let sb = Sandbox::new("failures");
        let missing_cfg = sb.config(Some("/nonexistent/codex-bin"));
        let svc = SessionService::start_with_config(missing_cfg);
        recv_until(&svc.updates, Duration::from_secs(5), |u| matches!(u, Update::Ready { .. }));

        svc.send(Request::Create { directory: sb.root.join("repo").to_string_lossy().into_owned(), goal: "Missing bin".into() }).unwrap();
        let Update::Batch { events, sessions, live, .. } = recv_until(&svc.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Create), .. })
        }) else { unreachable!() };
        assert!(events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { operation, .. } if operation == "start_session")));
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].status, Some(SessionStatus::Crashed));
        assert!(!live.contains(&sessions[0].id));
        let first_id = sessions[0].id.clone();
        drop(svc);

        // Unavailable tmux on second service preserves first session and reports start failure on new create.
        let mut no_tmux_cfg = sb.config(Some("/bin/sh"));
        no_tmux_cfg.tmux_executable = Some("/nonexistent/tmux-bin".into());
        let svc2 = SessionService::start_with_config(no_tmux_cfg);
        let Update::Ready { sessions, .. } = recv_until(&svc2.updates, Duration::from_secs(5), |u| matches!(u, Update::Ready { .. })) else { unreachable!() };
        assert!(sessions.iter().any(|s| s.id == first_id));

        svc2.send(Request::Create { directory: sb.root.join("repo").to_string_lossy().into_owned(), goal: "No tmux".into() }).unwrap();
        let Update::Batch { events, sessions, .. } = recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Create), .. })
        }) else { unreachable!() };
        assert!(events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { operation, .. } if operation == "start_session")));
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().any(|s| s.id == first_id));
    }

    #[test]
    fn storage_error_produces_fatal_and_failed_delete_preserves_session() {
        let sb = Sandbox::new("store");
        let mut bad_cfg = sb.config(None);
        // Point db_path at an existing directory so SQLite open fails.
        bad_cfg.db_path = sb.root.join("repo").to_string_lossy().into_owned();
        let svc = SessionService::start_with_config(bad_cfg);
        let Update::Fatal(msg) = recv_until(&svc.updates, Duration::from_secs(5), |u| matches!(u, Update::Fatal(_))) else { unreachable!() };
        assert!(msg.contains("Cannot open session storage"));

        // Create a live session, make the DB directory & file read-only, and verify failed delete preserves both record and pane.
        let agent = sb.root.join("bin/codex");
        std::fs::write(&agent, "#!/bin/sh\nsleep 30\n").unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let db_dir = sb.root.join("db");
        std::fs::create_dir_all(&db_dir).unwrap();
        let mut cfg = sb.config(Some(agent.to_str().unwrap()));
        let db_path = db_dir.join("s.sqlite");
        cfg.db_path = db_path.to_string_lossy().into_owned();
        let svc2 = SessionService::start_with_config(cfg.clone());
        recv_until(&svc2.updates, Duration::from_secs(5), |u| matches!(u, Update::Ready { .. }));

        svc2.send(Request::Create { directory: sb.root.join("repo").to_string_lossy().into_owned(), goal: "Keep on failed delete".into() }).unwrap();
        let Update::Batch { sessions, live, .. } = recv_until(&svc2.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Create), .. })
        }) else { unreachable!() };
        let id = sessions[0].id.clone();
        assert!(live.contains(&id));
        drop(svc2);

        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o444)).unwrap();
        std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let svc3 = SessionService::start_with_config(cfg);
        recv_until(&svc3.updates, Duration::from_secs(5), |u| matches!(u, Update::Ready { .. }));
        svc3.send(Request::Delete { id: id.clone(), remove_worktree: false }).unwrap();
        let Update::Batch { events, sessions, live, .. } = recv_until(&svc3.updates, Duration::from_secs(5), |u| {
            matches!(u, Update::Batch { action: Some(Action::Delete), .. })
        }) else { unreachable!() };
        std::fs::set_permissions(&db_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert!(events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { operation, .. } if operation == "delete_session")));
        assert_eq!(sessions.len(), 1);
        assert!(live.contains(&id));
    }
}
