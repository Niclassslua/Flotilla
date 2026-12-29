//! The core's public shape: commands in, ordered events out.
//!
//! One worker thread owns all `SessionEngine` state, so commands apply in the
//! order they were sent and events leave in the order they happened. UIs never
//! touch state directly; they send a `Command` and react to `Event`s on their
//! own thread.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::domain::{AgentEffort, AgentKind, SessionMode, SessionStatus, SessionWaitingReason};
use crate::hooks::config::HookGlobalConfigPaths;
use crate::hooks::pi::PI_IDLE_CAUSE;
use crate::runtime::tmux::{TmuxConfig, TmuxPaneExit};
use crate::session::lifecycle::{
    CreateSessionInput, LifecycleEvent, SessionEngine, SessionRuntimeConfig,
};
use crate::session::status::CoreStatusObservation;
use crate::settings::{CoreAppSettings, load_settings_file};
use crate::store::{CoreIssueLinkRecord, CoreProjectRecord, CoreSessionRecord, StoreError};

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreConfig {
    pub db_path: String,
    pub settings_path: Option<String>,
    pub support_dir: String,
    pub default_worktree_dir: String,
    pub tmux: Option<TmuxConfig>,
    pub tmux_executable: Option<String>,
    pub git_executable: Option<String>,
    pub hook_global_paths: HookGlobalConfigPaths,
    pub host_name: Option<String>,
    pub host_bundle_identifier: Option<String>,
    pub base_environment: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Command {
    Transition {
        session_id: String,
        to: SessionStatus,
    },
    LoadFleet,
    SaveProject {
        project: CoreProjectRecord,
    },
    DeleteProject {
        project_id: String,
    },
    SaveSession {
        session: CoreSessionRecord,
    },
    CreateSession {
        id: Option<String>,
        title: String,
        goal: String,
        agent: AgentKind,
        model: Option<String>,
        effort: Option<AgentEffort>,
        project_id: Option<String>,
        working_directory: String,
        use_new_worktree: bool,
        branch_name: Option<String>,
        starting_mode: SessionMode,
        auto_start: bool,
        linked_issue: Option<CoreIssueLinkRecord>,
    },
    StartSession {
        session_id: String,
        cols: u16,
        rows: u16,
        reattaching: bool,
        deliver_goal: bool,
    },
    StopSession {
        session_id: String,
        including_detached: bool,
    },
    DeliverMessage {
        session_id: String,
        text: String,
    },
    EnablePolling {
        home: String,
    },
    RestoreAll,
    RestoreExistingPanes,
    ReattachLiveSession {
        session_id: String,
    },
    PollHooks {
        session_id: String,
    },
    ObserveHookLine {
        session_id: String,
        line: String,
    },
    PollScreen {
        session_id: String,
    },
    ObserveScreen {
        session_id: String,
        screen_text: String,
    },
    ObserveAppServer {
        session_id: String,
        observation: CoreStatusObservation,
        reported_agent_session_id: Option<String>,
    },
    DiscoverMetadata {
        session_id: String,
        home: Option<String>,
        antigravity_brain: Option<String>,
        allow_cli: bool,
    },
    CaptureScrollback {
        session_id: String,
    },
    ProcessExited {
        session_id: String,
        exit_code: i32,
        screen_text: Option<String>,
    },
    RestartSession {
        session_id: String,
        fresh: bool,
    },
    DeleteSession {
        session_id: String,
        remove_worktree: Option<bool>,
        delete_branch: Option<bool>,
    },
    UpdateSettings {
        settings: CoreAppSettings,
    },
    HandoffSession {
        session_id: String,
        agent: AgentKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum CoreError {
    Unavailable,
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => write!(f, "Core worker is unavailable after shutdown"),
        }
    }
}

impl std::error::Error for CoreError {}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FleetSnapshot {
    pub version: u64,
    pub projects: Vec<CoreProjectRecord>,
    pub sessions: Vec<CoreSessionRecord>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreEvent {
    pub seq: u64,
    pub command_id: Option<String>,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Event {
    StatusChanged {
        session_id: String,
        from: Option<SessionStatus>,
        to: SessionStatus,
        waiting_reason: Option<SessionWaitingReason>,
        /// The agent finished a turn, which is worth announcing; a session can also
        /// become ready because its agent only started or was cancelled.
        finished: bool,
    },
    TransitionRefused {
        session_id: String,
        from: Option<SessionStatus>,
        to: SessionStatus,
    },
    WaitingNotificationRequested {
        session_id: String,
        reason: Option<SessionWaitingReason>,
        cause: Option<String>,
    },
    FleetLoaded {
        session_count: u64,
        project_count: u64,
    },
    ProjectSaved {
        project: CoreProjectRecord,
    },
    ProjectDeleted {
        project_id: String,
    },
    SessionCreated {
        session: CoreSessionRecord,
    },
    SessionStarted {
        session_id: String,
        tmux_session: Option<String>,
    },
    SessionRestored {
        session_id: String,
        reattached: bool,
    },
    MetadataUpdated {
        session_id: String,
        agent_session_id: Option<String>,
        title: String,
    },
    ScrollbackCaptured {
        session_id: String,
        bytes_len: u64,
    },
    RestoreRetryFreshRecommended {
        session_id: String,
    },
    SessionDeleted {
        session_id: String,
    },
    ProcessExited {
        session_id: String,
        pane_exit: Option<TmuxPaneExit>,
    },
    OperationFailed {
        operation: String,
        session_id: Option<String>,
        message: String,
    },
    CommandCompleted {
        command_id: String,
        succeeded: bool,
    },
}

/// Implemented by each UI. Called on the core's worker thread; implementations
/// hand the event to their own UI thread and return quickly.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: CoreEvent);
}

enum WorkerMessage {
    Cmd {
        command_id: Option<String>,
        command: Command,
    },
    GetSession(String, mpsc::Sender<Option<CoreSessionRecord>>),
    ListSessions(mpsc::Sender<Vec<CoreSessionRecord>>),
    GetFleet(mpsc::Sender<FleetSnapshot>),
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Core {
    messages: Mutex<Option<mpsc::Sender<WorkerMessage>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Core {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(sink: Arc<dyn EventSink>) -> Arc<Self> {
        let support = std::env::temp_dir().join(format!("flotilla-core-{}", uuid::Uuid::new_v4()));
        let cfg = SessionRuntimeConfig::memory_default(&support);
        let engine = SessionEngine::open(cfg).expect("open in-memory SessionEngine");
        Self::spawn_with_engine(engine, sink)
    }

    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn with_config(
        config: CoreConfig,
        sink: Arc<dyn EventSink>,
    ) -> Result<Arc<Self>, StoreError> {
        let settings = match &config.settings_path {
            Some(path) if std::path::Path::new(path).exists() => {
                load_settings_file(path.clone(), config.default_worktree_dir.clone()).settings
            }
            _ => CoreAppSettings::default_with_worktree_dir(&config.default_worktree_dir),
        };
        let env = if config.base_environment.is_empty() {
            std::env::vars().collect()
        } else {
            config.base_environment
        };
        let rt_cfg = SessionRuntimeConfig {
            db_path: config.db_path,
            support_dir: config.support_dir,
            default_worktree_dir: config.default_worktree_dir,
            tmux: config.tmux,
            tmux_executable: config.tmux_executable,
            git_executable: config.git_executable,
            hook_global_paths: config.hook_global_paths,
            host_name: config.host_name,
            host_bundle_identifier: config.host_bundle_identifier,
            base_environment: env,
            settings,
            companion_runtimes: Arc::default(),
        };
        Self::with_runtime_config(rt_cfg, sink)
    }

    /// Queues a command. Returns false once the core has shut down.
    pub fn send(&self, command: Command) -> bool {
        match &*self.messages.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(tx) => tx
                .send(WorkerMessage::Cmd {
                    command_id: None,
                    command,
                })
                .is_ok(),
            None => false,
        }
    }

    /// Queues a correlated command. Every resulting event carries `command_id`,
    /// followed by `Event::CommandCompleted { command_id, succeeded }`.
    pub fn send_tracked(&self, command_id: String, command: Command) -> bool {
        match &*self.messages.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(tx) => tx
                .send(WorkerMessage::Cmd {
                    command_id: Some(command_id),
                    command,
                })
                .is_ok(),
            None => false,
        }
    }

    pub fn session_snapshot(
        &self,
        session_id: String,
    ) -> Result<Option<CoreSessionRecord>, CoreError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        let sent = {
            let guard = self.messages.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().is_some_and(|tx| {
                tx.send(WorkerMessage::GetSession(session_id, reply_tx))
                    .is_ok()
            })
        };
        if !sent {
            return Err(CoreError::Unavailable);
        }
        reply_rx.recv().map_err(|_| CoreError::Unavailable)
    }

    pub fn sessions_snapshot(&self) -> Result<Vec<CoreSessionRecord>, CoreError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        let sent = {
            let guard = self.messages.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_ref()
                .is_some_and(|tx| tx.send(WorkerMessage::ListSessions(reply_tx)).is_ok())
        };
        if !sent {
            return Err(CoreError::Unavailable);
        }
        reply_rx.recv().map_err(|_| CoreError::Unavailable)
    }

    pub fn fleet_snapshot(&self) -> Result<FleetSnapshot, CoreError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        let sent = {
            let guard = self.messages.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_ref()
                .is_some_and(|tx| tx.send(WorkerMessage::GetFleet(reply_tx)).is_ok())
        };
        if !sent {
            return Err(CoreError::Unavailable);
        }
        reply_rx.recv().map_err(|_| CoreError::Unavailable)
    }

    /// Stops accepting commands, drains the queue, and waits for the worker.
    pub fn shutdown(&self) {
        self.messages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(worker) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // Called from inside `on_event` (the worker itself): joining would deadlock.
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

impl Core {
    pub fn with_runtime_config(
        config: SessionRuntimeConfig,
        sink: Arc<dyn EventSink>,
    ) -> Result<Arc<Self>, StoreError> {
        Ok(Self::spawn_with_engine(SessionEngine::open(config)?, sink))
    }

    fn spawn_with_engine(mut engine: SessionEngine, sink: Arc<dyn EventSink>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel::<WorkerMessage>();
        let worker = std::thread::Builder::new()
            .name("flotilla-core".into())
            .spawn(move || {
                let mut seq: u64 = 0;
                let interval = Duration::from_millis(500);
                let mut poll_home = None;
                let mut next_poll = Instant::now() + interval;
                let mut next_metadata = Instant::now();
                loop {
                    let msg = if poll_home.is_some() || engine.has_pending_handoffs() {
                        if Instant::now() >= next_poll {
                            let discover = Instant::now() >= next_metadata;
                            if discover {
                                next_metadata = Instant::now() + Duration::from_secs(5);
                            }
                            let mut events = engine.poll_handoffs();
                            if let Some(home) = poll_home.as_deref() {
                                events.extend(engine.poll_active_sessions(home, discover));
                            }
                            for event in translate_events(events) {
                                seq += 1;
                                sink.on_event(CoreEvent {
                                    seq,
                                    command_id: None,
                                    event,
                                });
                            }
                            next_poll = Instant::now() + interval;
                        }
                        match rx.recv_timeout(next_poll.saturating_duration_since(Instant::now())) {
                            Ok(msg) => msg,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match rx.recv() {
                            Ok(msg) => msg,
                            Err(_) => break,
                        }
                    };
                    match msg {
                        WorkerMessage::Cmd {
                            command_id,
                            command,
                        } => {
                            let events = match command {
                                Command::EnablePolling { home } => {
                                    poll_home = Some(home);
                                    Vec::new()
                                }
                                command => execute_command(&mut engine, command),
                            };
                            let translated = translate_events(events);
                            let succeeded = !translated.iter().any(|ev| {
                                matches!(
                                    ev,
                                    Event::OperationFailed { .. } | Event::TransitionRefused { .. }
                                )
                            });
                            for ev in translated {
                                seq += 1;
                                sink.on_event(CoreEvent {
                                    seq,
                                    command_id: command_id.clone(),
                                    event: ev,
                                });
                            }
                            if let Some(cmd_id) = command_id {
                                seq += 1;
                                sink.on_event(CoreEvent {
                                    seq,
                                    command_id: Some(cmd_id.clone()),
                                    event: Event::CommandCompleted {
                                        command_id: cmd_id,
                                        succeeded,
                                    },
                                });
                            }
                        }
                        WorkerMessage::GetSession(id, reply) => {
                            let _ = reply.send(engine.session(&id).cloned());
                        }
                        WorkerMessage::ListSessions(reply) => {
                            let _ = reply.send(engine.all_sessions());
                        }
                        WorkerMessage::GetFleet(reply) => {
                            let _ = reply.send(FleetSnapshot {
                                version: seq,
                                projects: engine.all_projects(),
                                sessions: engine.all_sessions(),
                            });
                        }
                    }
                }
            })
            .expect("spawn core worker");
        Arc::new(Self {
            messages: Mutex::new(Some(tx)),
            worker: Mutex::new(Some(worker)),
        })
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn execute_command(engine: &mut SessionEngine, command: Command) -> Vec<LifecycleEvent> {
    match command {
        Command::Transition { session_id, to } => vec![engine.transition_direct(&session_id, to)],
        Command::LoadFleet => engine.load_fleet(),
        Command::SaveProject { project } => engine.save_project(project),
        Command::DeleteProject { project_id } => engine.delete_project(&project_id),
        Command::SaveSession { session } => engine.save_session(session),
        Command::CreateSession {
            id,
            title,
            goal,
            agent,
            model,
            effort,
            project_id,
            working_directory,
            use_new_worktree,
            branch_name,
            starting_mode,
            auto_start,
            linked_issue,
        } => engine.create_session_with_issue(
            CreateSessionInput {
                id,
                title,
                goal,
                agent,
                model,
                effort,
                project_id,
                working_directory,
                use_new_worktree,
                branch_name,
                starting_mode,
                auto_start,
            },
            linked_issue,
        ),
        Command::StartSession {
            session_id,
            cols,
            rows,
            reattaching,
            deliver_goal,
        } => engine.start_session_with_goal(&session_id, cols, rows, reattaching, deliver_goal),
        Command::StopSession {
            session_id,
            including_detached,
        } => engine.stop_session(&session_id, including_detached),
        Command::DeliverMessage { session_id, text } => engine.deliver_message(&session_id, &text),
        Command::EnablePolling { .. } => unreachable!("poll scheduling is handled by the worker"),
        Command::RestoreAll => engine.restore_all(),
        Command::RestoreExistingPanes => engine.restore_existing_panes(),
        Command::ReattachLiveSession { session_id } => engine.reattach_live_session(&session_id),
        Command::PollHooks { session_id } => engine.poll_hooks(&session_id),
        Command::ObserveHookLine { session_id, line } => {
            engine.observe_hook_line(&session_id, &line)
        }
        Command::PollScreen { session_id } => engine.poll_screen(&session_id),
        Command::ObserveScreen {
            session_id,
            screen_text,
        } => engine.observe_screen_text(&session_id, &screen_text),
        Command::ObserveAppServer {
            session_id,
            observation,
            reported_agent_session_id,
        } => engine.observe_app_server(&session_id, observation, reported_agent_session_id),
        Command::DiscoverMetadata {
            session_id,
            home,
            antigravity_brain,
            allow_cli,
        } => engine.discover_metadata(&session_id, home, antigravity_brain, allow_cli),
        Command::CaptureScrollback { session_id } => engine.capture_scrollback(&session_id),
        Command::ProcessExited {
            session_id,
            exit_code,
            screen_text,
        } => engine.handle_process_exit(&session_id, exit_code, screen_text),
        Command::RestartSession { session_id, fresh } => engine.restart_session(&session_id, fresh),
        Command::DeleteSession {
            session_id,
            remove_worktree,
            delete_branch,
        } => engine.delete_session(&session_id, remove_worktree, delete_branch),
        Command::HandoffSession { session_id, agent } => engine.handoff_session(&session_id, agent),
        Command::UpdateSettings { settings } => {
            engine.update_settings(settings);
            Vec::new()
        }
    }
}

fn translate_events(events: Vec<LifecycleEvent>) -> Vec<Event> {
    let mut out = Vec::new();
    for ev in events {
        match ev {
            LifecycleEvent::FleetLoaded {
                session_count,
                project_count,
            } => out.push(Event::FleetLoaded {
                session_count: session_count as u64,
                project_count: project_count as u64,
            }),
            LifecycleEvent::StatusChanged {
                session_id,
                from,
                to,
                waiting_reason,
                notify_waiting,
                cause,
            } => {
                out.push(Event::StatusChanged {
                    session_id: session_id.clone(),
                    from,
                    to,
                    waiting_reason,
                    finished: to == SessionStatus::ReadyForReview
                        && !cause.as_ref().is_some_and(|c| c.starts_with(PI_IDLE_CAUSE)),
                });
                if notify_waiting {
                    out.push(Event::WaitingNotificationRequested {
                        session_id,
                        reason: waiting_reason,
                        cause,
                    });
                }
            }
            LifecycleEvent::TransitionRefused {
                session_id,
                from,
                to,
                ..
            } => {
                out.push(Event::TransitionRefused {
                    session_id,
                    from,
                    to,
                });
            }
            LifecycleEvent::SessionCreated { session } => {
                out.push(Event::SessionCreated { session })
            }
            LifecycleEvent::SessionStarted {
                session_id,
                tmux_session,
            } => {
                out.push(Event::SessionStarted {
                    session_id,
                    tmux_session,
                });
            }
            LifecycleEvent::SessionRestored {
                session_id,
                reattached,
            } => {
                out.push(Event::SessionRestored {
                    session_id,
                    reattached,
                });
            }
            LifecycleEvent::MetadataUpdated {
                session_id,
                agent_session_id,
                title,
            } => {
                out.push(Event::MetadataUpdated {
                    session_id,
                    agent_session_id,
                    title,
                });
            }
            LifecycleEvent::ScrollbackCaptured {
                session_id,
                bytes_len,
            } => {
                out.push(Event::ScrollbackCaptured {
                    session_id,
                    bytes_len: bytes_len as u64,
                });
            }
            LifecycleEvent::RestoreRetryFreshRecommended { session_id } => {
                out.push(Event::RestoreRetryFreshRecommended { session_id });
            }
            LifecycleEvent::ProjectSaved { project } => out.push(Event::ProjectSaved { project }),
            LifecycleEvent::ProjectDeleted { project_id } => {
                out.push(Event::ProjectDeleted { project_id })
            }
            LifecycleEvent::ProcessExited {
                session_id,
                pane_exit,
            } => {
                out.push(Event::ProcessExited {
                    session_id,
                    pane_exit,
                });
            }
            LifecycleEvent::SessionDeleted { session_id } => {
                out.push(Event::SessionDeleted { session_id })
            }
            LifecycleEvent::OperationFailed {
                operation,
                session_id,
                message,
            } => {
                out.push(Event::OperationFailed {
                    operation,
                    session_id,
                    message,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::*;

    struct Recorder(Mutex<Vec<CoreEvent>>);

    impl Recorder {
        fn new() -> Arc<Self> {
            Arc::new(Self(Mutex::new(Vec::new())))
        }
        fn take(&self) -> Vec<CoreEvent> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    impl EventSink for Recorder {
        fn on_event(&self, event: CoreEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    #[test]
    fn worker_applies_legal_transitions_and_refuses_crashed_to_ready_in_order() {
        let sink = Recorder::new();
        let core = Core::new(sink.clone());

        assert!(core.send(Command::Transition {
            session_id: "s1".into(),
            to: Working
        }));
        assert!(core.send(Command::Transition {
            session_id: "s1".into(),
            to: WaitingForInput
        }));
        assert!(core.send(Command::Transition {
            session_id: "s1".into(),
            to: Crashed
        }));
        assert!(core.send_tracked(
            "cmd-refused".into(),
            Command::Transition {
                session_id: "s1".into(),
                to: ReadyForReview
            }
        ));
        assert!(core.send_tracked(
            "cmd-restart".into(),
            Command::Transition {
                session_id: "s1".into(),
                to: Working
            }
        ));
        core.shutdown();

        assert!(!core.send(Command::Transition {
            session_id: "s1".into(),
            to: WaitingForInput
        }));
        assert!(!core.send_tracked(
            "cmd-after".into(),
            Command::Transition {
                session_id: "s1".into(),
                to: WaitingForInput
            }
        ));
        assert_eq!(core.fleet_snapshot(), Err(CoreError::Unavailable));
        assert_eq!(core.sessions_snapshot(), Err(CoreError::Unavailable));
        assert_eq!(
            core.session_snapshot("s1".into()),
            Err(CoreError::Unavailable)
        );

        let recorded = sink.take();
        let seqs: Vec<u64> = recorded.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6, 7, 8]);

        assert_eq!(
            recorded
                .into_iter()
                .map(|e| (e.command_id, e.event))
                .collect::<Vec<_>>(),
            vec![
                (
                    None,
                    Event::StatusChanged {
                        session_id: "s1".into(),
                        from: None,
                        to: Working,
                        waiting_reason: None,
                        finished: false
                    }
                ),
                (
                    None,
                    Event::StatusChanged {
                        session_id: "s1".into(),
                        from: Some(Working),
                        to: WaitingForInput,
                        waiting_reason: None,
                        finished: false
                    }
                ),
                (
                    None,
                    Event::WaitingNotificationRequested {
                        session_id: "s1".into(),
                        reason: None,
                        cause: Some("direct transition".into()),
                    }
                ),
                (
                    None,
                    Event::StatusChanged {
                        session_id: "s1".into(),
                        from: Some(WaitingForInput),
                        to: Crashed,
                        waiting_reason: None,
                        finished: false
                    }
                ),
                (
                    Some("cmd-refused".into()),
                    Event::TransitionRefused {
                        session_id: "s1".into(),
                        from: Some(Crashed),
                        to: ReadyForReview
                    }
                ),
                (
                    Some("cmd-refused".into()),
                    Event::CommandCompleted {
                        command_id: "cmd-refused".into(),
                        succeeded: false
                    }
                ),
                (
                    Some("cmd-restart".into()),
                    Event::StatusChanged {
                        session_id: "s1".into(),
                        from: Some(Crashed),
                        to: Working,
                        waiting_reason: None,
                        finished: false
                    }
                ),
                (
                    Some("cmd-restart".into()),
                    Event::CommandCompleted {
                        command_id: "cmd-restart".into(),
                        succeeded: true
                    }
                ),
            ]
        );
    }

    #[test]
    fn fleet_snapshot_tracks_monotonic_version_and_projects() {
        let sink = Recorder::new();
        let core = Core::new(sink);

        let initial = core.fleet_snapshot().expect("initial fleet");
        assert_eq!(initial.version, 0);
        assert!(initial.projects.is_empty());
        assert!(initial.sessions.is_empty());

        let project = CoreProjectRecord {
            is_collaborative: false,
            id: "p1".into(),
            name: "Flotilla".into(),
            root_path: "/tmp/flotilla".into(),
            icon: None,
            accent_color: None,
        };
        assert!(core.send_tracked(
            "save-p1".into(),
            Command::SaveProject {
                project: project.clone()
            }
        ));
        let after = core.fleet_snapshot().expect("fleet after save");
        assert!(after.version >= 2);
        assert_eq!(after.projects, vec![project]);

        core.shutdown();
    }
}
