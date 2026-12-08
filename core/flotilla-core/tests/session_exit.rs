use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

use flotilla_core::core::{Command, Core, CoreConfig, Event, EventSink};
use flotilla_core::domain::{AgentKind, SessionMode, SessionStatus};
use flotilla_core::hooks::config::{hook_event_file_path, HookGlobalConfigPaths};
use flotilla_core::runtime::tmux::{tmux_list_sessions, tmux_session_name, TmuxConfig, TmuxPaneExit, TmuxServerLifetime};
use flotilla_core::runtime::{locate_executable, run_command, CommandSpec};
use flotilla_core::settings::{save_settings_file, CoreAppSettings};
use flotilla_core::store::{CoreIssueLinkRecord, StoreError};

struct Sandbox {
    root: PathBuf,
    tmux_exe: Option<String>,
    tmux_cfg: Option<TmuxConfig>,
}

impl Sandbox {
    fn new(tag: &str) -> Self {
        let short = &Uuid::new_v4().simple().to_string()[..8];
        let root = std::env::temp_dir().join(format!("fx-{tag}-{short}"));
        fs::create_dir_all(&root).unwrap();
        Self { root, tmux_exe: None, tmux_cfg: None }
    }

    fn tmux_config(&mut self, tmux_exe: String, socket: &str) -> TmuxConfig {
        let ttmp = self.root.join("t");
        fs::create_dir_all(&ttmp).unwrap();
        let cfg = TmuxConfig {
            socket_name: socket.into(),
            support_dir: self.root.join("sup").to_string_lossy().into_owned(),
            lifetime: TmuxServerLifetime::Daemon,
            fallback_if_unavailable: false,
            tmux_tmp_dir: Some(ttmp.to_string_lossy().into_owned()),
        };
        self.tmux_exe = Some(tmux_exe);
        self.tmux_cfg = Some(cfg.clone());
        cfg
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        if let (Some(exe), Some(cfg)) = (&self.tmux_exe, &self.tmux_cfg) {
            let mut env = HashMap::new();
            if let Some(t) = &cfg.tmux_tmp_dir {
                env.insert("TMUX_TMPDIR".into(), t.clone());
            }
            let _ = run_command(
                CommandSpec {
                    executable: exe.clone(),
                    arguments: ["-L", &cfg.socket_name, "kill-server"].map(String::from).into(),
                    working_directory: None,
                    environment_overrides: env,
                    removed_environment_keys: vec![],
                    stdin: None,
                    timeout_ms: Some(2_000),
                },
                None,
            );
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct EventCollector {
    events: Mutex<Vec<Event>>,
}

impl EventCollector {
    fn new() -> Arc<Self> {
        Arc::new(Self { events: Mutex::new(Vec::new()) })
    }

    fn snapshot(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }

    fn wait_for<F>(&self, timeout: Duration, mut pred: F) -> bool
    where
        F: FnMut(&[Event]) -> bool,
    {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if pred(&self.events.lock().unwrap()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        pred(&self.events.lock().unwrap())
    }
}

impl EventSink for EventCollector {
    fn on_event(&self, envelope: flotilla_core::core::CoreEvent) {
        self.events.lock().unwrap().push(envelope.event);
    }
}

fn git_env() -> HashMap<String, String> {
    HashMap::from([
        ("GIT_TERMINAL_PROMPT".into(), "0".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
    ])
}

fn init_git_repo(repo_dir: &Path) {
    fs::create_dir_all(repo_dir).unwrap();
    let git = locate_executable("git".into(), None, None, vec![]).expect("git installed");
    for args in [
        vec!["init"],
        vec!["config", "user.email", "test@flotilla.dev"],
        vec!["config", "user.name", "Flotilla Test"],
    ] {
        let out = run_command(
            CommandSpec {
                executable: git.clone(),
                arguments: args.into_iter().map(String::from).collect(),
                working_directory: Some(repo_dir.to_string_lossy().into_owned()),
                environment_overrides: git_env(),
                removed_environment_keys: vec![],
                stdin: None,
                timeout_ms: Some(5_000),
            },
            None,
        )
        .unwrap();
        assert_eq!(out.exit_code, 0, "git setup failed: {}", out.stderr);
    }
    fs::write(repo_dir.join("README.md"), "# Flotilla Exit Test\n").unwrap();
    for args in [vec!["add", "."], vec!["commit", "-m", "initial"]] {
        let out = run_command(
            CommandSpec {
                executable: git.clone(),
                arguments: args.into_iter().map(String::from).collect(),
                working_directory: Some(repo_dir.to_string_lossy().into_owned()),
                environment_overrides: git_env(),
                removed_environment_keys: vec![],
                stdin: None,
                timeout_ms: Some(5_000),
            },
            None,
        )
        .unwrap();
        assert_eq!(out.exit_code, 0, "git commit failed: {}", out.stderr);
    }
}

#[test]
fn core_end_to_end_session_lifecycle_tmux_hooks_restart_restore_and_delete() {
    let tmux_exe = locate_executable("tmux".into(), None, None, vec![]).expect("tmux installed");
    let mut sb = Sandbox::new("e2e");
    let short = &Uuid::new_v4().simple().to_string()[..8];
    let tmux_cfg = sb.tmux_config(tmux_exe.clone(), &format!("fxe2e-{short}"));
    let support_dir = sb.root.join("sup");
    let wt_dir = sb.root.join("wt");
    let repo_dir = sb.root.join("repo");
    fs::create_dir_all(&support_dir).unwrap();
    fs::create_dir_all(&wt_dir).unwrap();
    init_git_repo(&repo_dir);

    // Scripted agent: ignores args, writes a Claude hook event JSONL line into FLOTILLA_HOOK_EVENT_FILE,
    // emits ANSI text to the tmux pane, and stays alive for restore + reattach checks.
    let agent_script = sb.root.join("mock-claude.sh");
    let args_log = sb.root.join("agent-args.log");
    fs::write(
        &agent_script,
        format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", args_log.display())
            + r#"printf '\033[32mAGENT_READY_ANSI\033[0m\n'
if [ -n "${FLOTILLA_HOOK_EVENT_FILE:-}" ]; then
  printf '{"hook_event_name":"Stop","session_id":"native-e2e-1","stop_hook_active":false}\n' >> "$FLOTILLA_HOOK_EVENT_FILE"
fi
sleep 30
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&agent_script, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let settings_path = sb.root.join("settings.json");
    let mut settings = CoreAppSettings::default_with_worktree_dir(&wt_dir.to_string_lossy());
    settings.agent_overrides.paths.insert("claudeCode".into(), agent_script.to_string_lossy().into_owned());
    save_settings_file(settings_path.to_string_lossy().into_owned(), settings).unwrap();

    let db_path = sb.root.join("state.sqlite");
    let core_cfg = CoreConfig {
        db_path: db_path.to_string_lossy().into_owned(),
        settings_path: Some(settings_path.to_string_lossy().into_owned()),
        support_dir: support_dir.to_string_lossy().into_owned(),
        default_worktree_dir: wt_dir.to_string_lossy().into_owned(),
        tmux: Some(tmux_cfg.clone()),
        tmux_executable: Some(tmux_exe.clone()),
        git_executable: None,
        hook_global_paths: HookGlobalConfigPaths::default(),
        host_name: Some("Flotilla".into()),
        host_bundle_identifier: Some("com.niclassslua.flotilla".into()),
        base_environment: std::env::vars().collect(),
    };

    let core_cfg_restore = core_cfg.clone();
    let sid = Uuid::new_v4().to_string();
    let issue = CoreIssueLinkRecord {
        number: 42, title: "Ship M2".into(), url: "https://example.test/issues/42".into(),
    };
    let sink1 = EventCollector::new();
    let core1 = Core::with_config(core_cfg.clone(), sink1.clone()).expect("open core1");

    assert!(core1.send(Command::CreateSession {
        id: Some(sid.clone()),
        title: "Exit E2E".into(),
        goal: "Ship M2".into(),
        agent: AgentKind::ClaudeCode,
        model: None,
        effort: None,
        project_id: None,
        working_directory: repo_dir.to_string_lossy().into_owned(),
        use_new_worktree: true,
        branch_name: Some("feat-s4-e2e".into()),
        starting_mode: SessionMode::Act,
        auto_start: true,
        linked_issue: Some(issue.clone()),
    }));

    assert!(sink1.wait_for(Duration::from_secs(5), |evs| {
        evs.iter().any(|e| matches!(e, Event::SessionStarted { session_id, .. } if session_id == &sid))
    }), "expected SessionStarted; got {:?}", sink1.snapshot());

    assert!(sink1.snapshot().iter().any(|event| matches!(
        event, Event::SessionCreated { session }
            if session.id == sid && session.linked_issue.as_ref() == Some(&issue)
    )), "the first projected session must include its issue link");

    // Wait briefly for scripted agent inside tmux pane to write Stop hook JSONL.
    let ev_file = PathBuf::from(hook_event_file_path(sid.clone(), support_dir.to_string_lossy().into_owned()));
    let hook_ready = {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if fs::read_to_string(&ev_file).is_ok_and(|c| c.contains("native-e2e-1")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        fs::read_to_string(&ev_file).unwrap_or_default().contains("native-e2e-1")
    };
    assert!(hook_ready, "mock agent inside tmux did not emit Stop hook JSONL to {ev_file:?}");

    assert!(core1.send(Command::PollHooks { session_id: sid.clone() }));
    assert!(sink1.wait_for(Duration::from_secs(3), |evs| {
        evs.iter().any(|e| matches!(e, Event::StatusChanged { session_id, to: SessionStatus::ReadyForReview, .. } if session_id == &sid))
    }), "expected ReadyForReview from hook; got {:?}", sink1.snapshot());

    // Capture scrollback and shut down first Core (simulating app/server restart while daemon tmux pane lives).
    assert!(core1.send(Command::CaptureScrollback { session_id: sid.clone() }));
    assert!(sink1.wait_for(Duration::from_secs(3), |evs| {
        evs.iter().any(|e| matches!(e, Event::ScrollbackCaptured { session_id, bytes_len } if session_id == &sid && *bytes_len > 0))
    }));
    let snap1 = core1.session_snapshot(sid.clone()).expect("core available").expect("session snapshot");
    assert!(String::from_utf8_lossy(&snap1.terminal_scrollback).contains("AGENT_READY_ANSI"));
    let created_wt_path = snap1.worktree.as_ref().expect("worktree created").worktree_path.clone();
    assert!(Path::new(&created_wt_path).exists());
    core1.shutdown();

    // Restart Core against same DB & daemon tmux server -> RestoreAll reattaches without duplicating pane.
    let sink2 = EventCollector::new();
    let core2 = Core::with_config(core_cfg.clone(), sink2.clone()).expect("open core2");
    assert!(core2.send(Command::RestoreAll));
    assert!(sink2.wait_for(Duration::from_secs(5), |evs| {
        evs.iter().any(|e| matches!(e, Event::SessionRestored { session_id, reattached: true } if session_id == &sid))
    }), "expected SessionRestored(reattached: true); got {:?}", sink2.snapshot());

    let snap2 = core2.session_snapshot(sid.clone()).expect("core available").expect("restored snapshot");
    assert_eq!(snap2.linked_issue, Some(issue));
    assert!(String::from_utf8_lossy(&snap2.terminal_scrollback).contains("AGENT_READY_ANSI"));

    // Post-reattach hook line (UserPromptSubmit -> Working) must be tailed from EOF (B11).
    let mut handle = fs::OpenOptions::new().append(true).open(&ev_file).unwrap();
    use std::io::Write;
    writeln!(handle, r#"{{"hook_event_name":"UserPromptSubmit","session_id":"native-e2e-1"}}"#).unwrap();
    drop(handle);

    assert!(core2.send(Command::PollHooks { session_id: sid.clone() }));
    assert!(sink2.wait_for(Duration::from_secs(3), |evs| {
        evs.iter().any(|e| matches!(e, Event::StatusChanged { session_id, to: SessionStatus::Working, .. } if session_id == &sid))
    }), "expected post-reattach Working; got {:?}", sink2.snapshot());

    // Server dies while the session is Working -> restore must relaunch with --resume, not fresh.
    core2.shutdown();
    let _ = run_command(CommandSpec {
        executable: tmux_exe.clone(),
        arguments: ["-L", &tmux_cfg.socket_name, "kill-server"].map(String::from).into(),
        working_directory: None,
        environment_overrides: HashMap::from([("TMUX_TMPDIR".into(), tmux_cfg.tmux_tmp_dir.clone().unwrap())]),
        removed_environment_keys: vec![],
        stdin: None,
        timeout_ms: Some(2_000),
    }, None);
    let sink2 = EventCollector::new();
    let core2 = Core::with_config(core_cfg_restore, sink2.clone()).expect("open core3");
    assert!(core2.send(Command::RestoreAll));
    assert!(sink2.wait_for(Duration::from_secs(5), |evs| {
        evs.iter().any(|e| matches!(e, Event::SessionRestored { session_id, reattached: false } if session_id == &sid))
    }), "expected relaunch restore; got {:?}", sink2.snapshot());
    let resumed = {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5)
            && fs::read_to_string(&args_log).unwrap_or_default().lines().count() < 2
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        fs::read_to_string(&args_log).unwrap_or_default()
    };
    let last = resumed.lines().last().unwrap_or_default();
    assert!(last.contains("--resume"), "dead-pane restore must resume, got args: {last}");

    // Delete session with worktree & branch cleanup.
    assert!(core2.send(Command::DeleteSession {
        session_id: sid.clone(),
        remove_worktree: Some(true),
        delete_branch: Some(true),
    }));
    assert!(sink2.wait_for(Duration::from_secs(5), |evs| {
        evs.iter().any(|e| matches!(e, Event::SessionDeleted { session_id } if session_id == &sid))
    }));
    core2.shutdown();

    let live_tmux = tmux_list_sessions(tmux_exe, tmux_cfg);
    assert!(!live_tmux.contains(&tmux_session_name(sid)), "tmux pane must be killed on delete");
    assert!(!Path::new(&created_wt_path).exists(), "worktree directory must be removed");
}

#[test]
fn session_exit_failure_paths_missing_tmux_unwritable_hooks_locked_db_and_newer_migration() {
    let sb = Sandbox::new("fail");

    // 1. Missing tmux binary
    {
        let dir = sb.root.join("missing-tmux");
        fs::create_dir_all(&dir).unwrap();
        let sink = EventCollector::new();
        let cfg = CoreConfig {
            db_path: ":memory:".into(),
            settings_path: None,
            support_dir: dir.to_string_lossy().into_owned(),
            default_worktree_dir: dir.join("wt").to_string_lossy().into_owned(),
            tmux: Some(TmuxConfig {
                socket_name: "unused".into(),
                support_dir: dir.to_string_lossy().into_owned(),
                lifetime: TmuxServerLifetime::Daemon,
                fallback_if_unavailable: false,
                tmux_tmp_dir: None,
            }),
            tmux_executable: Some("/nonexistent/flotilla-missing-tmux".into()),
            git_executable: None,
            hook_global_paths: HookGlobalConfigPaths::default(),
            host_name: None,
            host_bundle_identifier: None,
            base_environment: HashMap::new(),
        };
        let core = Core::with_config(cfg, sink.clone()).unwrap();
        let sid = Uuid::new_v4().to_string();
        assert!(core.send(Command::CreateSession {
            id: Some(sid.clone()),
            title: "Missing tmux".into(),
            goal: "".into(),
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            project_id: None,
            working_directory: dir.to_string_lossy().into_owned(),
            use_new_worktree: false,
            branch_name: None,
            starting_mode: SessionMode::Act,
            auto_start: true,
            linked_issue: None,
        }));
        assert!(sink.wait_for(Duration::from_secs(3), |evs| {
            evs.iter().any(|e| matches!(e, Event::OperationFailed { operation, session_id: Some(s), .. } if operation == "start_session" && s == &sid))
        }));
        core.shutdown();
    }

    // 2. Unwritable event directory (support_dir is a regular file so `mkdir support/hooks` fails deterministically, even under root)
    {
        let dir = sb.root.join("unwritable-hooks");
        fs::create_dir_all(&dir).unwrap();
        let blocker_file = dir.join("support-file-blocker");
        fs::write(&blocker_file, b"not-a-dir").unwrap();
        let sink = EventCollector::new();
        let cfg = CoreConfig {
            db_path: ":memory:".into(),
            settings_path: None,
            support_dir: blocker_file.to_string_lossy().into_owned(),
            default_worktree_dir: dir.join("wt").to_string_lossy().into_owned(),
            tmux: None,
            tmux_executable: None,
            git_executable: None,
            hook_global_paths: HookGlobalConfigPaths::default(),
            host_name: None,
            host_bundle_identifier: None,
            base_environment: HashMap::new(),
        };
        let core = Core::with_config(cfg, sink.clone()).unwrap();
        let sid = Uuid::new_v4().to_string();
        assert!(core.send(Command::CreateSession {
            id: Some(sid.clone()),
            title: "Unwritable hooks".into(),
            goal: "".into(),
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            project_id: None,
            working_directory: dir.to_string_lossy().into_owned(),
            use_new_worktree: false,
            branch_name: None,
            starting_mode: SessionMode::Act,
            auto_start: true,
            linked_issue: None,
        }));
        assert!(sink.wait_for(Duration::from_secs(3), |evs| {
            evs.iter().any(|e| matches!(e, Event::OperationFailed { operation, session_id: Some(s), .. } if operation == "prepare_hooks" && s == &sid))
        }));
        core.shutdown();
    }

    // 3. Locked SQLite DB (exclusive lock held on second connection fails cleanly with StoreError::Sqlite)
    {
        let dir = sb.root.join("locked-db");
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("state.sqlite");
        {
            let _seed = flotilla_core::store::CoreSessionStore::open_path(&db).unwrap();
        }
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("BEGIN EXCLUSIVE;").unwrap();

        let cfg = CoreConfig {
            db_path: db.to_string_lossy().into_owned(),
            settings_path: None,
            support_dir: dir.to_string_lossy().into_owned(),
            default_worktree_dir: dir.join("wt").to_string_lossy().into_owned(),
            tmux: None,
            tmux_executable: None,
            git_executable: None,
            hook_global_paths: HookGlobalConfigPaths::default(),
            host_name: None,
            host_bundle_identifier: None,
            base_environment: HashMap::new(),
        };
        // WAL lets readers through an exclusive writer, so opening succeeds; the
        // first write must surface as OperationFailed after busy_timeout, not panic.
        let sink = EventCollector::new();
        let core = Core::with_config(cfg, sink.clone()).expect("open under writer lock (WAL readers allowed)");
        let sid = Uuid::new_v4().to_string();
        assert!(core.send(Command::CreateSession {
            id: Some(sid.clone()),
            title: "Locked DB".into(),
            goal: "".into(),
            agent: AgentKind::ClaudeCode,
            model: None,
            effort: None,
            project_id: None,
            working_directory: dir.to_string_lossy().into_owned(),
            use_new_worktree: false,
            branch_name: None,
            starting_mode: SessionMode::Act,
            auto_start: false,
            linked_issue: None,
        }));
        assert!(sink.wait_for(Duration::from_secs(10), |evs| {
            evs.iter().any(|e| matches!(e, Event::OperationFailed { operation, session_id: Some(s), .. } if operation == "create_session" && s == &sid))
        }), "locked DB write did not fail cleanly: {:?}", sink.snapshot());
        conn.execute_batch("ROLLBACK;").unwrap();
        core.shutdown();
    }

    // 4. Newer-build DB (unknown migration refused cleanly)
    {
        let dir = sb.root.join("newer-db");
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("future.sqlite");
        {
            let _seed = flotilla_core::store::CoreSessionStore::open_path(&db).unwrap();
        }
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute("INSERT INTO grdb_migrations (identifier) VALUES ('v999_future_feature')", []).unwrap();
        drop(conn);

        let cfg = CoreConfig {
            db_path: db.to_string_lossy().into_owned(),
            settings_path: None,
            support_dir: dir.to_string_lossy().into_owned(),
            default_worktree_dir: dir.join("wt").to_string_lossy().into_owned(),
            tmux: None,
            tmux_executable: None,
            git_executable: None,
            hook_global_paths: HookGlobalConfigPaths::default(),
            host_name: None,
            host_bundle_identifier: None,
            base_environment: HashMap::new(),
        };
        let res = Core::with_config(cfg, EventCollector::new());
        assert!(
            matches!(res, Err(StoreError::UnknownMigration { ref identifier }) if identifier == "v999_future_feature"),
            "expected UnknownMigration, got {:?}", res.as_ref().err()
        );
    }
}

/// M2 manual check with the real installed Claude Code CLI (spends one tiny prompt).
/// Run: `FLOTILLA_LIVE_PROVIDER=1 cargo test --test session_exit live_claude -- --ignored --nocapture`
#[test]
#[ignore = "needs an installed, logged-in claude; run manually"]
fn live_claude_create_hook_status_restart_resume_and_delete() {
    if std::env::var("FLOTILLA_LIVE_PROVIDER").as_deref() != Ok("1") {
        eprintln!("skipped: set FLOTILLA_LIVE_PROVIDER=1");
        return;
    }
    let tmux_exe = locate_executable("tmux".into(), None, None, vec![]).expect("tmux installed");
    locate_executable("claude".into(), None, None, vec![]).expect("claude installed");
    let mut sb = Sandbox::new("live");
    let short = &Uuid::new_v4().simple().to_string()[..8];
    let tmux_cfg = sb.tmux_config(tmux_exe.clone(), &format!("fxlive-{short}"));
    let support_dir = sb.root.join("sup");
    let work = sb.root.join("work");
    fs::create_dir_all(&support_dir).unwrap();
    fs::create_dir_all(&work).unwrap();

    let core_cfg = CoreConfig {
        db_path: sb.root.join("state.sqlite").to_string_lossy().into_owned(),
        settings_path: None,
        support_dir: support_dir.to_string_lossy().into_owned(),
        default_worktree_dir: sb.root.join("wt").to_string_lossy().into_owned(),
        tmux: Some(tmux_cfg.clone()),
        tmux_executable: Some(tmux_exe.clone()),
        git_executable: None,
        hook_global_paths: HookGlobalConfigPaths::default(),
        host_name: Some("Flotilla".into()),
        host_bundle_identifier: Some("com.niclassslua.flotilla".into()),
        base_environment: std::env::vars().collect(),
    };
    let sid = Uuid::new_v4().to_string();
    let pane = tmux_session_name(sid.clone());
    let ev_file = PathBuf::from(hook_event_file_path(sid.clone(), support_dir.to_string_lossy().into_owned()));

    let tmux = |args: &[&str]| {
        let mut env = HashMap::new();
        env.insert("TMUX_TMPDIR".to_string(), tmux_cfg.tmux_tmp_dir.clone().unwrap());
        let mut a = vec!["-L".to_string(), tmux_cfg.socket_name.clone()];
        a.extend(args.iter().map(|s| s.to_string()));
        run_command(CommandSpec { executable: tmux_exe.clone(), arguments: a, working_directory: None,
            environment_overrides: env, removed_environment_keys: vec![], stdin: None, timeout_ms: Some(5_000) }, None)
    };
    // Poll hooks until `pred` holds, accepting the folder-trust prompt if it appears.
    let drive = |core: &Core, sink: &EventCollector, secs: u64, pred: &dyn Fn(&[Event]) -> bool| -> bool {
        let start = Instant::now();
        let mut trust_seen = 0;
        while start.elapsed() < Duration::from_secs(secs) {
            if let Ok(out) = tmux(&["capture-pane", "-p", "-t", &pane]) {
                // Claude's trust prompt preselects "No, exit" in some versions:
                // move to the "Yes" row first, confirm only once it is selected.
                if out.stdout.contains("❯ Yes, I trust this folder") || out.stdout.contains("❯ 1. Yes") {
                    let _ = tmux(&["send-keys", "-t", &pane, "Enter"]);
                } else if out.stdout.contains("Yes, I trust this folder") {
                    // An arrow sent before Claude reads input arrives as a bare Esc,
                    // which cancels the prompt: wait until it has been up ~2s.
                    trust_seen += 1;
                    if trust_seen == 4 {
                        let _ = tmux(&["send-keys", "-t", &pane, "Down"]);
                    }
                }
            }
            core.send(Command::PollHooks { session_id: sid.clone() });
            if pred(&sink.snapshot()) { return true; }
            std::thread::sleep(Duration::from_millis(500));
        }
        pred(&sink.snapshot())
    };
    let ready = |sid: &str| { let sid = sid.to_string(); move |evs: &[Event]| evs.iter().any(|e|
        matches!(e, Event::StatusChanged { session_id, to: SessionStatus::ReadyForReview, .. } if *session_id == sid)) };

    // 1. Create + start: the goal is delivered at launch; Stop hook -> ReadyForReview.
    let sink1 = EventCollector::new();
    let core1 = Core::with_config(core_cfg.clone(), sink1.clone()).expect("open core1");
    assert!(core1.send(Command::CreateSession {
        id: Some(sid.clone()),
        title: "Live M2".into(),
        goal: "Reply with exactly the word OK. Do not use any tools.".into(),
        agent: AgentKind::ClaudeCode,
        model: None,
        effort: None,
        project_id: None,
        working_directory: work.to_string_lossy().into_owned(),
        use_new_worktree: false,
        branch_name: None,
        starting_mode: SessionMode::Act,
        auto_start: true,
        linked_issue: None,
    }));
    assert!(drive(&core1, &sink1, 120, &ready(&sid)),
        "no ReadyForReview from live hooks; events {:?}\nhook file: {}\npane: {:?}",
        sink1.snapshot(), fs::read_to_string(&ev_file).unwrap_or_default(),
        tmux(&["capture-pane", "-p", "-t", &pane]).map(|o| o.stdout));
    let hooks1 = fs::read_to_string(&ev_file).unwrap_or_default();
    let snap1 = core1.session_snapshot(sid.clone()).expect("core available").expect("snapshot");
    let agent_id = snap1.agent_session_id.clone().expect("agent session id assigned");
    assert!(hooks1.contains(&agent_id), "hook lines carry the assigned Claude session id");
    let names: Vec<String> = hooks1.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v["hook_event_name"].as_str().map(String::from)).collect();
    eprintln!("LIVE hooks after first turn: {names:?}");
    core1.shutdown();

    // 2. Kill the tmux server (agent dies) -> new Core restores by resuming the same conversation.
    let _ = tmux(&["kill-server"]);
    let sink2 = EventCollector::new();
    let core2 = Core::with_config(core_cfg, sink2.clone()).expect("open core2");
    assert!(core2.send(Command::RestoreAll));
    assert!(sink2.wait_for(Duration::from_secs(10), |evs| evs.iter().any(|e|
        matches!(e, Event::SessionRestored { session_id, reattached: false } if *session_id == sid))),
        "expected relaunch restore; got {:?}", sink2.snapshot());
    let resumed = {
        let start = Instant::now();
        let mut ok = false;
        while start.elapsed() < Duration::from_secs(60) && !ok {
            let _ = drive(&core2, &sink2, 1, &|_| false);
            let now = fs::read_to_string(&ev_file).unwrap_or_default();
            ok = now.len() > hooks1.len() && now[hooks1.len()..].contains("SessionStart") && now[hooks1.len()..].contains(&agent_id);
        }
        ok
    };
    assert!(resumed, "resumed claude did not report SessionStart for {agent_id}; pane: {:?}",
        tmux(&["capture-pane", "-p", "-t", &pane]).map(|o| o.stdout));
    assert_eq!(core2.session_snapshot(sid.clone()).unwrap().unwrap().agent_session_id.as_deref(), Some(agent_id.as_str()));

    // 3. Delete kills the pane and removes side files.
    assert!(core2.send(Command::DeleteSession { session_id: sid.clone(), remove_worktree: None, delete_branch: None }));
    assert!(sink2.wait_for(Duration::from_secs(10), |evs| evs.iter().any(|e|
        matches!(e, Event::SessionDeleted { session_id } if *session_id == sid))));
    core2.shutdown();
    assert!(!tmux_list_sessions(tmux_exe.clone(), tmux_cfg.clone()).contains(&pane));
    assert!(!ev_file.exists(), "hook event file removed on delete");
    eprintln!("LIVE ok: agent session {agent_id}");
}

#[test]
fn locked_delete_preserves_running_session_and_worktree() {
    use flotilla_core::session::lifecycle::{CreateSessionInput, LifecycleEvent, SessionEngine, SessionRuntimeConfig};
    let tmux = locate_executable("tmux".into(), None, None, vec![]).expect("tmux installed");
    let short = &Uuid::new_v4().simple().to_string()[..8];
    let mut sb = Sandbox { root: PathBuf::from(format!("/tmp/fx-ld-{short}")), tmux_exe: None, tmux_cfg: None };
    fs::create_dir_all(&sb.root).unwrap();
    let tmux_cfg = sb.tmux_config(tmux.clone(), &format!("locked-{}", &Uuid::new_v4().simple().to_string()[..8]));
    let repo = sb.root.join("repo");
    let worktrees = sb.root.join("worktrees");
    let support = sb.root.join("sup");
    fs::create_dir_all(&worktrees).unwrap();
    fs::create_dir_all(&support).unwrap();
    init_git_repo(&repo);
    let script = sb.root.join("agent.sh");
    fs::write(&script, "#!/bin/sh\nsleep 60\n").unwrap();
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let db = sb.root.join("state.sqlite");
    let mut cfg = SessionRuntimeConfig::memory_default(&support);
    cfg.db_path = db.to_string_lossy().into_owned();
    cfg.default_worktree_dir = worktrees.to_string_lossy().into_owned();
    cfg.tmux = Some(tmux_cfg.clone());
    cfg.tmux_executable = Some(tmux.clone());
    cfg.settings.agent_overrides.paths.insert("codexCLI".into(), script.to_string_lossy().into_owned());
    let mut engine = SessionEngine::open(cfg).unwrap();
    let id = Uuid::new_v4().to_string();
    let events = engine.create_session(CreateSessionInput { id: Some(id.clone()), title: "locked delete".into(), goal: "test".into(), agent: AgentKind::CodexCli, model: None, effort: None, project_id: None, working_directory: repo.to_string_lossy().into_owned(), use_new_worktree: true, branch_name: Some("locked-delete-test".into()), starting_mode: SessionMode::Act, auto_start: true });
    assert!(events.iter().any(|e| matches!(e, LifecycleEvent::SessionStarted { tmux_session: Some(_), .. })), "{events:?}");
    let worktree = PathBuf::from(&engine.session(&id).unwrap().worktree.as_ref().unwrap().worktree_path);
    let session_name = tmux_session_name(id.clone());
    assert!(worktree.exists());
    assert!(tmux_list_sessions(tmux.clone(), tmux_cfg.clone()).contains(&session_name));
    let lock = rusqlite::Connection::open(&db).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let failed = engine.delete_session(&id, Some(true), Some(false));
    assert!(failed.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { operation, .. } if operation == "delete_session")), "{failed:?}");
    assert!(engine.session(&id).is_some(), "a failed durable delete must keep the session");
    assert!(worktree.exists(), "a failed durable delete must keep the worktree");
    assert!(tmux_list_sessions(tmux.clone(), tmux_cfg.clone()).contains(&session_name), "a failed durable delete must leave the agent running");
    lock.execute_batch("ROLLBACK;").unwrap();
    let count: i64 = lock.query_row("SELECT count(*) FROM session WHERE id = ?1", [&id], |row| row.get(0)).unwrap();
    assert_eq!(count, 1);
    let deleted = engine.delete_session(&id, Some(true), Some(false));
    assert!(deleted.iter().any(|e| matches!(e, LifecycleEvent::SessionDeleted { .. })), "{deleted:?}");
    assert!(!worktree.exists());
}

#[test]
fn tracked_message_restart_and_stop_control_the_owned_pane() {
    use std::os::unix::fs::PermissionsExt;

    let tmux = locate_executable("tmux".into(), None, None, vec![]).expect("tmux installed");
    let mut sandbox = Sandbox::new("commands");
    let tmux_config = sandbox.tmux_config(tmux.clone(), "isolated");
    let script = sandbox.root.join("claude.sh");
    let args_log = sandbox.root.join("args");
    let submitted = sandbox.root.join("submitted");
    fs::write(&script, format!(
        r#"#!/bin/sh
printf '%s\n' "$*" >> '{}'
printf '❯ '
while IFS= read -r line; do
    printf '%s\n' "$line" >> '{}'
    if [ "$line" = quit ]; then exit 42; fi
done
"#,
        args_log.display(), submitted.display()
    )).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let config = CoreConfig {
        db_path: sandbox.root.join("state.sqlite").to_string_lossy().into_owned(),
        settings_path: None,
        support_dir: tmux_config.support_dir.clone(),
        default_worktree_dir: sandbox.root.join("wt").to_string_lossy().into_owned(),
        tmux: Some(tmux_config.clone()),
        tmux_executable: Some(tmux.clone()),
        git_executable: None,
        hook_global_paths: HookGlobalConfigPaths::default(),
        host_name: None,
        host_bundle_identifier: None,
        base_environment: HashMap::new(),
    };
    let sink = EventCollector::new();
    let core = Core::with_config(config.clone(), sink.clone()).unwrap();
    let send = |core: &Core, sink: &EventCollector, id: &str, command, expected| {
        assert!(core.send_tracked(id.into(), command));
        assert!(sink.wait_for(Duration::from_secs(8), |events| events.iter().any(|event| matches!(
            event, Event::CommandCompleted { command_id, succeeded }
                if command_id == id && *succeeded == expected
        ))), "{id}: {:?}", sink.snapshot());
    };
    let mut settings = CoreAppSettings::default_with_worktree_dir(&sandbox.root.join("wt").to_string_lossy());
    settings.agent_overrides.paths.insert("claudeCode".into(), script.to_string_lossy().into_owned());
    send(&core, &sink, "settings", Command::UpdateSettings { settings }, true);
    let session_id = Uuid::new_v4().to_string();
    let pane = tmux_session_name(session_id.clone());
    let live_session = || tmux_list_sessions(tmux.clone(), tmux_config.clone()).contains(&pane);
    let deliver = |text: &str| Command::DeliverMessage { session_id: session_id.clone(), text: text.into() };
    let stop = |including_detached| Command::StopSession { session_id: session_id.clone(), including_detached };
    send(&core, &sink, "create", Command::CreateSession {
        id: Some(session_id.clone()),
        title: "Track A".into(),
        goal: "original goal".into(),
        agent: AgentKind::ClaudeCode,
        model: None,
        effort: None,
        project_id: None,
        working_directory: sandbox.root.to_string_lossy().into_owned(),
        use_new_worktree: false,
        branch_name: None,
        starting_mode: SessionMode::Act,
        auto_start: true,
        linked_issue: None,
    }, true);
    assert!(live_session());
    let mut original = core.session_snapshot(session_id.clone()).unwrap().unwrap();
    let original_identity = original.agent_session_id.clone().unwrap();
    original.native_transcript_path = Some(sandbox.root.join("original.jsonl").to_string_lossy().into_owned());
    send(&core, &sink, "save-transcript", Command::SaveSession { session: original }, true);
    send(&core, &sink, "empty", deliver(" \n "), false);
    send(&core, &sink, "message", deliver("  literal ; $text  "), true);

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if fs::read_to_string(&submitted).unwrap_or_default().contains("literal ; $text\n") {
            break;
        }
        assert!(Instant::now() < deadline, "the agent never read a submitted message");
        std::thread::sleep(Duration::from_millis(25));
    }

    send(&core, &sink, "poll", Command::EnablePolling { home: sandbox.root.to_string_lossy().into_owned() }, true);
    send(&core, &sink, "quit", deliver("quit"), true);
    // tmux 3.4 on Linux intermittently reports pane_dead=1 before reaping the child's exit code.
    assert!(sink.wait_for(Duration::from_secs(5), |events| events.iter().any(|event| matches!(
        event,
        Event::ProcessExited {
            session_id: id,
            pane_exit: None | Some(TmuxPaneExit::Status { code: 42 }),
        } if id == &session_id
    ))), "Core did not publish the dead pane status: {:?}", sink.snapshot());
    assert_eq!(core.session_snapshot(session_id.clone()).unwrap().unwrap().status, Some(SessionStatus::Crashed));
    send(&core, &sink, "dead", deliver("cannot submit to a dead pane"), false);

    send(&core, &sink, "fresh", Command::RestartSession { session_id: session_id.clone(), fresh: true }, true);
    let fresh = core.session_snapshot(session_id.clone()).unwrap().unwrap();
    let new_identity = fresh.agent_session_id.unwrap();
    assert_ne!(original_identity, new_identity);
    assert_eq!(fresh.native_transcript_path, None);
    assert_eq!(fresh.status, Some(SessionStatus::Working));
    let deadline = Instant::now() + Duration::from_secs(3);
    let args = loop {
        let args = fs::read_to_string(&args_log).unwrap_or_default();
        if args.lines().count() == 2 { break args; }
        assert!(Instant::now() < deadline, "replacement agent did not launch: {args}");
        std::thread::sleep(Duration::from_millis(25));
    };
    let launch = args.lines().last().unwrap();
    assert!(launch.contains(&new_identity), "{launch}");
    assert!(!launch.contains("--resume") && !launch.contains("original goal"), "{launch}");

    send(&core, &sink, "stop-owned", stop(false), true);
    assert!(!live_session());
    assert!(core.session_snapshot(session_id.clone()).unwrap().is_some());
    send(&core, &sink, "stopped", deliver("cannot submit after stopping"), false);
    send(&core, &sink, "start", Command::StartSession {
        session_id: session_id.clone(), cols: 120, rows: 36, reattaching: true, deliver_goal: false,
    }, true);
    core.shutdown();
    assert!(live_session());

    let sink = EventCollector::new();
    let core = Core::with_config(config, sink.clone()).unwrap();
    send(&core, &sink, "leave-detached", stop(false), true);
    assert!(live_session());
    send(&core, &sink, "stop-detached", stop(true), true);
    assert!(!live_session());
    assert!(core.session_snapshot(session_id).unwrap().is_some());
}
