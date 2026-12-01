//! The core's public shape: commands in, ordered events out.
//!
//! One worker thread owns all `SessionEngine` state, so commands apply in the
//! order they were sent and events leave in the order they happened. UIs never
//! touch state directly; they send a `Command` and react to `Event`s on their
//! own thread.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use crate::domain::{AgentEffort, AgentKind, SessionMode, SessionStatus, SessionWaitingReason};
use crate::hooks::config::HookGlobalConfigPaths;
use crate::runtime::tmux::TmuxConfig;
use crate::session::lifecycle::{
    CreateSessionInput, LifecycleEvent, SessionEngine, SessionRuntimeConfig,
};
use crate::session::status::CoreStatusObservation;
use crate::settings::{load_settings_file, CoreAppSettings};
use crate::store::{CoreProjectRecord, CoreSessionRecord, StoreError};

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
    Transition { session_id: String, to: SessionStatus },
    LoadFleet,
    SaveProject { project: CoreProjectRecord },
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
    },
    StartSession { session_id: String, cols: u16, rows: u16, reattaching: bool },
    RestoreAll,
    PollHooks { session_id: String },
    ObserveHookLine { session_id: String, line: String },
    PollScreen { session_id: String },
    ObserveScreen { session_id: String, screen_text: String },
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
    CaptureScrollback { session_id: String },
    ProcessExited { session_id: String, exit_code: i32, screen_text: Option<String> },
    RestartSession { session_id: String, fresh: bool },
    DeleteSession { session_id: String, remove_worktree: Option<bool>, delete_branch: Option<bool> },
    UpdateSettings { settings: CoreAppSettings },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Event {
    StatusChanged { session_id: String, from: Option<SessionStatus>, to: SessionStatus },
    TransitionRefused { session_id: String, from: Option<SessionStatus>, to: SessionStatus },
    WaitingNotificationRequested { session_id: String, reason: Option<SessionWaitingReason>, cause: Option<String> },
    FleetLoaded { session_count: u64, project_count: u64 },
    SessionCreated { session: CoreSessionRecord },
    SessionStarted { session_id: String, tmux_session: Option<String> },
    SessionRestored { session_id: String, reattached: bool },
    MetadataUpdated { session_id: String, agent_session_id: Option<String>, title: String },
    ScrollbackCaptured { session_id: String, bytes_len: u64 },
    RestoreRetryFreshRecommended { session_id: String },
    SessionDeleted { session_id: String },
    OperationFailed { operation: String, session_id: Option<String>, message: String },
}

/// Implemented by each UI. Called on the core's worker thread; implementations
/// hand the event to their own UI thread and return quickly.
#[cfg_attr(feature = "ffi", uniffi::export(with_foreign))]
pub trait EventSink: Send + Sync {
    fn on_event(&self, event: Event);
}

enum WorkerMessage {
    Cmd(Command),
    GetSession(String, mpsc::Sender<Option<CoreSessionRecord>>),
    ListSessions(mpsc::Sender<Vec<CoreSessionRecord>>),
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
    pub fn with_config(config: CoreConfig, sink: Arc<dyn EventSink>) -> Result<Arc<Self>, StoreError> {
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
        };
        let engine = SessionEngine::open(rt_cfg)?;
        Ok(Self::spawn_with_engine(engine, sink))
    }

    /// Queues a command. Returns false once the core has shut down.
    pub fn send(&self, command: Command) -> bool {
        match &*self.messages.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(tx) => tx.send(WorkerMessage::Cmd(command)).is_ok(),
            None => false,
        }
    }

    pub fn session_snapshot(&self, session_id: String) -> Option<CoreSessionRecord> {
        let (reply_tx, reply_rx) = mpsc::channel();
        let sent = {
            let guard = self.messages.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().is_some_and(|tx| tx.send(WorkerMessage::GetSession(session_id, reply_tx)).is_ok())
        };
        if sent {
            reply_rx.recv().ok().flatten()
        } else {
            None
        }
    }

    pub fn sessions_snapshot(&self) -> Vec<CoreSessionRecord> {
        let (reply_tx, reply_rx) = mpsc::channel();
        let sent = {
            let guard = self.messages.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().is_some_and(|tx| tx.send(WorkerMessage::ListSessions(reply_tx)).is_ok())
        };
        if sent {
            reply_rx.recv().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// Stops accepting commands, drains the queue, and waits for the worker.
    pub fn shutdown(&self) {
        self.messages.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(worker) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // Called from inside `on_event` (the worker itself): joining would deadlock.
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }
}

impl Core {
    fn spawn_with_engine(mut engine: SessionEngine, sink: Arc<dyn EventSink>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel::<WorkerMessage>();
        let worker = std::thread::Builder::new()
            .name("flotilla-core".into())
            .spawn(move || {
                for msg in rx {
                    match msg {
                        WorkerMessage::Cmd(cmd) => {
                            let events = execute_command(&mut engine, cmd);
                            for ev in translate_events(events) {
                                sink.on_event(ev);
                            }
                        }
                        WorkerMessage::GetSession(id, reply) => {
                            let _ = reply.send(engine.session(&id).cloned());
                        }
                        WorkerMessage::ListSessions(reply) => {
                            let _ = reply.send(engine.all_sessions());
                        }
                    }
                }
            })
            .expect("spawn core worker");
        Arc::new(Self { messages: Mutex::new(Some(tx)), worker: Mutex::new(Some(worker)) })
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
        } => engine.create_session(CreateSessionInput {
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
        }),
        Command::StartSession { session_id, cols, rows, reattaching } => {
            engine.start_session(&session_id, cols, rows, reattaching)
        }
        Command::RestoreAll => engine.restore_all(),
        Command::PollHooks { session_id } => engine.poll_hooks(&session_id),
        Command::ObserveHookLine { session_id, line } => engine.observe_hook_line(&session_id, &line),
        Command::PollScreen { session_id } => engine.poll_screen(&session_id),
        Command::ObserveScreen { session_id, screen_text } => engine.observe_screen_text(&session_id, &screen_text),
        Command::ObserveAppServer { session_id, observation, reported_agent_session_id } => {
            engine.observe_app_server(&session_id, observation, reported_agent_session_id)
        }
        Command::DiscoverMetadata { session_id, home, antigravity_brain, allow_cli } => {
            engine.discover_metadata(&session_id, home, antigravity_brain, allow_cli)
        }
        Command::CaptureScrollback { session_id } => engine.capture_scrollback(&session_id),
        Command::ProcessExited { session_id, exit_code, screen_text } => {
            engine.handle_process_exit(&session_id, exit_code, screen_text)
        }
        Command::RestartSession { session_id, fresh } => engine.restart_session(&session_id, fresh),
        Command::DeleteSession { session_id, remove_worktree, delete_branch } => {
            engine.delete_session(&session_id, remove_worktree, delete_branch)
        }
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
            LifecycleEvent::FleetLoaded { session_count, project_count } => out.push(Event::FleetLoaded {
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
                out.push(Event::StatusChanged { session_id: session_id.clone(), from, to });
                if notify_waiting {
                    out.push(Event::WaitingNotificationRequested {
                        session_id,
                        reason: waiting_reason,
                        cause,
                    });
                }
            }
            LifecycleEvent::TransitionRefused { session_id, from, to, .. } => {
                out.push(Event::TransitionRefused { session_id, from, to });
            }
            LifecycleEvent::SessionCreated { session } => out.push(Event::SessionCreated { session }),
            LifecycleEvent::SessionStarted { session_id, tmux_session } => {
                out.push(Event::SessionStarted { session_id, tmux_session });
            }
            LifecycleEvent::SessionRestored { session_id, reattached } => {
                out.push(Event::SessionRestored { session_id, reattached });
            }
            LifecycleEvent::MetadataUpdated { session_id, agent_session_id, title } => {
                out.push(Event::MetadataUpdated { session_id, agent_session_id, title });
            }
            LifecycleEvent::ScrollbackCaptured { session_id, bytes_len } => {
                out.push(Event::ScrollbackCaptured { session_id, bytes_len: bytes_len as u64 });
            }
            LifecycleEvent::RestoreRetryFreshRecommended { session_id } => {
                out.push(Event::RestoreRetryFreshRecommended { session_id });
            }
            LifecycleEvent::SessionDeleted { session_id } => out.push(Event::SessionDeleted { session_id }),
            LifecycleEvent::OperationFailed { operation, session_id, message } => {
                out.push(Event::OperationFailed { operation, session_id, message });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::*;

    struct Recorder(Mutex<Vec<Event>>);

    impl Recorder {
        fn new() -> Arc<Self> { Arc::new(Self(Mutex::new(Vec::new()))) }
        fn take(&self) -> Vec<Event> { std::mem::take(&mut *self.0.lock().unwrap()) }
    }

    impl EventSink for Recorder {
        fn on_event(&self, event: Event) { self.0.lock().unwrap().push(event); }
    }

    #[test]
    fn worker_applies_legal_transitions_and_refuses_crashed_to_ready_in_order() {
        let sink = Recorder::new();
        let core = Core::new(sink.clone());

        assert!(core.send(Command::Transition { session_id: "s1".into(), to: Working }));
        assert!(core.send(Command::Transition { session_id: "s1".into(), to: WaitingForInput }));
        assert!(core.send(Command::Transition { session_id: "s1".into(), to: Crashed }));
        assert!(core.send(Command::Transition { session_id: "s1".into(), to: ReadyForReview }));
        assert!(core.send(Command::Transition { session_id: "s1".into(), to: Working }));
        core.shutdown();

        assert!(!core.send(Command::Transition { session_id: "s1".into(), to: WaitingForInput }));

        assert_eq!(sink.take(), vec![
            Event::StatusChanged { session_id: "s1".into(), from: None, to: Working },
            Event::StatusChanged { session_id: "s1".into(), from: Some(Working), to: WaitingForInput },
            Event::WaitingNotificationRequested {
                session_id: "s1".into(),
                reason: None,
                cause: Some("direct transition".into()),
            },
            Event::StatusChanged { session_id: "s1".into(), from: Some(WaitingForInput), to: Crashed },
            Event::TransitionRefused { session_id: "s1".into(), from: Some(Crashed), to: ReadyForReview },
            Event::StatusChanged { session_id: "s1".into(), from: Some(Crashed), to: Working },
        ]);
    }
}
