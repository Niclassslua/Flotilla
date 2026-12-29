//! Session lifecycle policies, tmux scrollback capture, metadata discovery policies,
//! and the stateful `SessionEngine` owned by `Core`.
//!
//! Covers S3 bug fixes:
//! - B12: narrow missing-conversation resume failure detection (only clear `agent_session_id`
//!   on explicit provider missing-conversation errors; preserve across all other failures).
//! - B13 / B14 / B15: loss-free tmux `capture-pane -p -e -J -S -` scrollback capture on exit/shutdown.
//! - B19: explicit injected `support_dir` for event paths and metadata discovery.
//! - B20: `max(created_at, launch_started_at)` discovery lower-bound timestamp.
//! - B23: stop metadata polling once identity has been reported or resolved.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

use crate::agents::descriptor::{AgentResumeStrategy, agent_descriptor};
use crate::agents::discovery::discover_session_metadata;
use crate::agents::launch::{LaunchRequest, ResumeIntent, launch_plan};
use crate::domain::{
    AgentEffort, AgentKind, SessionMode, SessionStatus, SessionWaitingReason, generate_branch_name,
};
use crate::git::worktree::{CheckoutDecision, create_worktree, plan_checkout, remove_worktree};
use crate::git::{Git, GitError};
use crate::hooks::config::{
    EVENT_FILE_ENV_KEY, HookGlobalConfigPaths, cleanup_session_hook_files, event_file_path,
    hook_launch_arguments, prepare_hooks_impl,
};
use crate::hooks::events::{HookLine, HookTailerState, parse_hook_line_ref};
use crate::hooks::screen::observe_screen;
use crate::runtime::tmux::{
    TmuxConfig, TmuxPaneExit, TmuxWrapRequest, parse_tmux_pane_exit, run_tmux, tmux_capture_pane,
    tmux_capture_scrollback, tmux_configuration_contents, tmux_deliver_goal, tmux_kill_session,
    tmux_list_sessions, tmux_paste_goal, tmux_session_name, tmux_socket_path, tmux_wrap,
};
use crate::settings::{CoreAppSettings, CoreWorktreeOnSessionDelete};
use crate::store::{
    CoreIssueLinkRecord, CoreProjectRecord, CoreSessionRecord, CoreSessionStore,
    CoreWorktreeRecord, StoreError,
};

use super::status::{
    CoreObservationOutcome, CoreObservationSource, CoreStatusObservation, SessionStatusTracker,
    evaluate_observation,
};

mod handoff;
mod pi;

pub const TMUX_SCROLLBACK_MAX_BYTES: usize = 256 * 1024;

fn codex_composer_ready(screen: &str) -> bool {
    let lower = screen.to_lowercase();
    !lower.contains("trust this")
        && !lower.contains("trust the")
        && screen
            .lines()
            .any(|line| line.trim_start().starts_with('›'))
        && (lower.contains("for shortcuts") || lower.contains("context left"))
}

#[cfg(test)]
mod plan_readiness_tests {
    use super::codex_composer_ready;

    #[test]
    fn plan_delivery_waits_for_composer_and_avoids_trust_dialog() {
        assert!(codex_composer_ready("› \n? for shortcuts"));
        assert!(!codex_composer_ready(
            "Trust this folder?\n› Yes\n? for shortcuts"
        ));
        assert!(!codex_composer_ready("Starting Codex…"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum RestoreFailureKind {
    MissingConversation,
    BinaryMissing,
    FolderAccessDenied,
    PtyStartFailed,
    Cancelled,
    ConversationAlreadyActive,
    OtherCrash,
}

/// B12: returns `true` only when restoring should drop `agent_session_id` and retry fresh.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn can_retry_restore_error(kind: RestoreFailureKind) -> bool {
    matches!(kind, RestoreFailureKind::MissingConversation)
}

/// B12: returns `true` only when the agent exited non-zero with its explicit
/// missing-conversation message (never for auth/network/crash/live agents).
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn is_missing_conversation_output(
    agent: AgentKind,
    exit_code: i32,
    screen_text: String,
) -> bool {
    if exit_code == 0 {
        return false;
    }
    match agent {
        AgentKind::ClaudeCode => screen_text.contains("No conversation found with session ID:"),
        AgentKind::CodexCli => screen_text.contains("No saved session found with ID"),
        AgentKind::OpenCode => {
            screen_text.contains("Session not found:")
                || screen_text.contains("Invalid session ID:")
        }
        // Pi's saved file is checked before launch, and a failed restore keeps the identity.
        AgentKind::Antigravity | AgentKind::CursorAgent | AgentKind::Pi => false,
    }
}

/// Classifies a non-zero exit when attempting to resume a saved `agent_session_id`.
pub fn classify_resume_exit(
    agent: AgentKind,
    exit_code: i32,
    screen_text: &str,
) -> RestoreFailureKind {
    if is_missing_conversation_output(agent, exit_code, screen_text.to_string()) {
        RestoreFailureKind::MissingConversation
    } else {
        RestoreFailureKind::OtherCrash
    }
}

/// B20: discovery lower bound must never look earlier than the launch that started this run.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn discovery_since_ms(created_at_unix_ms: i64, launch_started_at_unix_ms: Option<i64>) -> i64 {
    match launch_started_at_unix_ms {
        Some(launch_ms) if launch_ms > created_at_unix_ms => launch_ms,
        _ => created_at_unix_ms,
    }
}

/// B23: stops metadata discovery polling once the session is inactive or its native identity
/// has been reported by a live signal (hook / app-server) or title discovery completed.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn should_continue_metadata_discovery(
    has_agent_session_id: bool,
    has_resolved_title: bool,
    identity_reported_live: bool,
    session_is_active: bool,
) -> bool {
    if !session_is_active {
        return false;
    }
    if has_agent_session_id && (identity_reported_live || has_resolved_title) {
        return false;
    }
    true
}

/// B13/B14/B15: captures tmux scrollback (`capture-pane -p -e -J -S -`), preserving the trailing
/// `max_bytes` cleanly on UTF-8 boundaries when valid UTF-8. Non-tmux sessions return `None`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn capture_tmux_scrollback(
    tmux_executable: String,
    config: TmuxConfig,
    session_id: String,
    max_bytes: Option<u32>,
) -> Option<Vec<u8>> {
    let session_name = tmux_session_name(session_id);
    let raw = tmux_capture_scrollback(tmux_executable, config, session_name)?;
    let cap = max_bytes
        .map(|b| b as usize)
        .unwrap_or(TMUX_SCROLLBACK_MAX_BYTES);
    Some(truncate_scrollback_tail(raw, cap))
}

pub fn truncate_scrollback_tail(bytes: Vec<u8>, max_bytes: usize) -> Vec<u8> {
    if max_bytes == 0 || bytes.is_empty() {
        return Vec::new();
    }
    if bytes.len() <= max_bytes {
        return bytes;
    }
    let mut start = bytes.len() - max_bytes;
    // Do not slice into a multi-byte UTF-8 continuation sequence when keeping tail text.
    while start < bytes.len() && (bytes[start] & 0b1100_0000) == 0b1000_0000 {
        start += 1;
    }
    bytes[start..].to_vec()
}

pub fn system_time_from_unix_ms(ms: i64) -> SystemTime {
    if ms <= 0 {
        UNIX_EPOCH
    } else {
        UNIX_EPOCH + Duration::from_millis(ms as u64)
    }
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct CreateSessionInput {
    pub id: Option<String>,
    pub title: String,
    pub goal: String,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub effort: Option<AgentEffort>,
    pub project_id: Option<String>,
    pub working_directory: String,
    pub use_new_worktree: bool,
    pub branch_name: Option<String>,
    pub starting_mode: SessionMode,
    pub auto_start: bool,
}

#[derive(Debug, Clone)]
pub struct SessionRuntimeConfig {
    pub db_path: String,
    pub support_dir: String,
    pub default_worktree_dir: String,
    pub tmux: Option<TmuxConfig>,
    pub tmux_executable: Option<String>,
    pub git_executable: Option<String>,
    pub hook_global_paths: HookGlobalConfigPaths,
    pub host_name: Option<String>,
    pub host_bundle_identifier: Option<String>,
    pub base_environment: HashMap<String, String>,
    pub settings: CoreAppSettings,
    /// While set, launches give the iPhone companion a control endpoint. Shared
    /// with the companion host, which is switched on and off at runtime.
    pub companion_runtimes: Arc<AtomicBool>,
}

impl SessionRuntimeConfig {
    pub fn memory_default(support_dir: &Path) -> Self {
        let wt_dir = support_dir.join("worktrees").to_string_lossy().into_owned();
        Self {
            db_path: ":memory:".into(),
            support_dir: support_dir.to_string_lossy().into_owned(),
            default_worktree_dir: wt_dir.clone(),
            tmux: None,
            tmux_executable: None,
            git_executable: None,
            hook_global_paths: HookGlobalConfigPaths::default(),
            host_name: Some("Flotilla".into()),
            host_bundle_identifier: Some("com.niclassslua.flotilla".into()),
            base_environment: std::env::vars().collect(),
            settings: CoreAppSettings::default_with_worktree_dir(&wt_dir),
            companion_runtimes: Arc::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LifecycleEvent {
    FleetLoaded {
        session_count: usize,
        project_count: usize,
    },
    StatusChanged {
        session_id: String,
        from: Option<SessionStatus>,
        to: SessionStatus,
        waiting_reason: Option<SessionWaitingReason>,
        notify_waiting: bool,
        cause: Option<String>,
    },
    TransitionRefused {
        session_id: String,
        from: Option<SessionStatus>,
        to: SessionStatus,
        reason: String,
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
        bytes_len: usize,
    },
    RestoreRetryFreshRecommended {
        session_id: String,
    },
    ProjectSaved {
        project: CoreProjectRecord,
    },
    ProjectDeleted {
        project_id: String,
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
}

enum PaneState {
    Live,
    Exited(Option<TmuxPaneExit>),
}

/// A probe error is transient unless tmux confirms the pane or socket is gone.
fn probe_pane(exe: &str, cfg: &TmuxConfig, name: &str) -> Option<PaneState> {
    let socket = tmux_socket_path(cfg);
    if matches!(Path::new(&socket).try_exists(), Ok(false)) {
        return Some(PaneState::Exited(None));
    }
    let out = run_tmux(
        exe,
        cfg,
        &[
            "display-message",
            "-p",
            "-t",
            name,
            "#{pane_dead} #{pane_dead_status} #{pane_dead_signal}",
        ],
        None,
        1_000,
        None,
    )
    .ok()?;
    if out.exit_code != 0 {
        let error = out.stderr.trim();
        return (error == format!("can't find session: {name}")
            || error == format!("can't find pane: {name}")
            || error == format!("no server running on {socket}"))
        .then_some(PaneState::Exited(None));
    }
    match out.stdout.split_whitespace().next() {
        Some("0") => Some(PaneState::Live),
        Some("1") => Some(PaneState::Exited(parse_tmux_pane_exit(out.stdout))),
        _ => None,
    }
}

pub struct SessionEngine {
    pub config: SessionRuntimeConfig,
    store: CoreSessionStore,
    git: Git,
    projects: HashMap<String, CoreProjectRecord>,
    sessions: HashMap<String, CoreSessionRecord>,
    statuses: HashMap<String, SessionStatus>,
    trackers: HashMap<String, SessionStatusTracker>,
    tailers: HashMap<String, HookTailerState>,
    launch_started_ms: HashMap<String, i64>,
    live_identity_reported: HashSet<String>,
    title_resolved: HashSet<String>,
    pending_resume_attempt: HashSet<String>,
    panes: HashMap<String, PaneState>,
    pi_runs: HashMap<String, pi::PiRun>,
}

impl SessionEngine {
    pub fn open(config: SessionRuntimeConfig) -> Result<Self, StoreError> {
        let store = if config.db_path == ":memory:" {
            CoreSessionStore::open_memory()?
        } else {
            CoreSessionStore::open_path(Path::new(&config.db_path))?
        };
        let git = Git::new(config.git_executable.clone(), HashMap::new());
        let mut engine = Self {
            config,
            store,
            git,
            projects: HashMap::new(),
            sessions: HashMap::new(),
            statuses: HashMap::new(),
            trackers: HashMap::new(),
            tailers: HashMap::new(),
            launch_started_ms: HashMap::new(),
            live_identity_reported: HashSet::new(),
            title_resolved: HashSet::new(),
            pending_resume_attempt: HashSet::new(),
            panes: HashMap::new(),
            pi_runs: HashMap::new(),
        };
        engine.load_fleet();
        Ok(engine)
    }

    pub fn load_fleet(&mut self) -> Vec<LifecycleEvent> {
        match self.store.load_all() {
            Ok(loaded) => {
                self.projects.clear();
                self.sessions.clear();
                self.statuses.clear();
                for p in loaded.projects {
                    self.projects.insert(p.id.clone(), p);
                }
                for s in loaded.sessions {
                    let has_progressed = s
                        .status
                        .is_some_and(|st| st != SessionStatus::ReadyForReview);
                    self.trackers
                        .entry(s.id.clone())
                        .or_insert_with(|| SessionStatusTracker::new(has_progressed));
                    if let Some(st) = s.status {
                        self.statuses.insert(s.id.clone(), st);
                        if let Some(t) = self.trackers.get_mut(&s.id) {
                            t.gate.should_notify(st);
                        }
                    }
                    self.sessions.insert(s.id.clone(), s);
                }
                vec![LifecycleEvent::FleetLoaded {
                    session_count: self.sessions.len(),
                    project_count: self.projects.len(),
                }]
            }
            Err(e) => vec![LifecycleEvent::OperationFailed {
                operation: "load_fleet".into(),
                session_id: None,
                message: e.to_string(),
            }],
        }
    }

    pub fn save_project(&mut self, project: CoreProjectRecord) -> Vec<LifecycleEvent> {
        if let Err(e) = self.store.save_project(project.clone()) {
            return vec![LifecycleEvent::OperationFailed {
                operation: "save_project".into(),
                session_id: None,
                message: e.to_string(),
            }];
        }
        self.projects.insert(project.id.clone(), project.clone());
        vec![LifecycleEvent::ProjectSaved { project }]
    }

    pub fn save_session(&mut self, session: CoreSessionRecord) -> Vec<LifecycleEvent> {
        if let Err(e) = self.store.save_session(session.clone()) {
            return vec![LifecycleEvent::OperationFailed {
                operation: "save_session".into(),
                session_id: Some(session.id),
                message: e.to_string(),
            }];
        }
        match session.status {
            Some(status) => {
                self.statuses.insert(session.id.clone(), status);
            }
            None => {
                self.statuses.remove(&session.id);
            }
        }
        self.sessions.insert(session.id.clone(), session.clone());
        vec![LifecycleEvent::SessionCreated { session }]
    }

    pub fn delete_project(&mut self, project_id: &str) -> Vec<LifecycleEvent> {
        if let Err(e) = self.store.delete_project(project_id.to_string()) {
            return vec![LifecycleEvent::OperationFailed {
                operation: "delete_project".into(),
                session_id: None,
                message: e.to_string(),
            }];
        }
        self.projects.remove(project_id);
        vec![LifecycleEvent::ProjectDeleted {
            project_id: project_id.to_string(),
        }]
    }

    pub fn all_projects(&self) -> Vec<CoreProjectRecord> {
        let mut list: Vec<_> = self.projects.values().cloned().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        list
    }

    pub fn session(&self, id: &str) -> Option<&CoreSessionRecord> {
        self.sessions.get(id)
    }

    pub fn all_sessions(&self) -> Vec<CoreSessionRecord> {
        let mut list: Vec<_> = self.sessions.values().cloned().collect();
        list.sort_by(|a, b| b.last_active_at_unix_ms.cmp(&a.last_active_at_unix_ms));
        list
    }

    pub fn update_settings(&mut self, settings: CoreAppSettings) {
        self.config.default_worktree_dir = settings.worktree_base_directory.clone();
        self.config.settings = settings;
        crate::git::attribution::refresh_payloads(
            Path::new(&self.config.support_dir),
            &self.config.settings,
            &self.all_sessions(),
        );
    }

    pub fn transition_direct(&mut self, session_id: &str, to: SessionStatus) -> LifecycleEvent {
        let from = self
            .statuses
            .get(session_id)
            .copied()
            .or_else(|| self.sessions.get(session_id).and_then(|s| s.status));
        let outcome = {
            let tracker = self
                .trackers
                .entry(session_id.to_string())
                .or_insert_with(|| SessionStatusTracker::new(from.is_some()));
            evaluate_observation(
                tracker,
                from,
                self.sessions.get(session_id).and_then(|s| s.waiting_reason),
                CoreStatusObservation {
                    status: to,
                    waiting_reason: None,
                    cause: Some("direct transition".into()),
                    suggests_agent_exit: false,
                    ends_turn: false,
                },
                CoreObservationSource::Hook,
            )
        };
        self.apply_outcome(session_id, from, to, outcome)
    }

    pub fn observe_status(
        &mut self,
        session_id: &str,
        obs: CoreStatusObservation,
        source: CoreObservationSource,
    ) -> Option<LifecycleEvent> {
        let (current_status, current_reason) = self
            .sessions
            .get(session_id)
            .map(|s| (s.status, s.waiting_reason))
            .unwrap_or_else(|| (self.statuses.get(session_id).copied(), None));
        let attempted = obs.status;
        let outcome = {
            let tracker = self
                .trackers
                .entry(session_id.to_string())
                .or_insert_with(|| SessionStatusTracker::new(current_status.is_some()));
            evaluate_observation(tracker, current_status, current_reason, obs, source)
        };
        if !outcome.accepted {
            return None;
        }
        if attempted != SessionStatus::Crashed {
            self.pending_resume_attempt.remove(session_id);
        }
        if !outcome.status_changed {
            return None;
        }
        Some(self.apply_outcome(session_id, current_status, attempted, outcome))
    }

    fn apply_outcome(
        &mut self,
        session_id: &str,
        from: Option<SessionStatus>,
        attempted: SessionStatus,
        outcome: CoreObservationOutcome,
    ) -> LifecycleEvent {
        if !outcome.status_changed {
            return LifecycleEvent::TransitionRefused {
                session_id: session_id.to_string(),
                from,
                to: attempted,
                reason: outcome.rejection_reason.unwrap_or_else(|| "refused".into()),
            };
        }
        let to = outcome.new_status.unwrap_or(attempted);
        let now = now_unix_ms();
        self.statuses.insert(session_id.to_string(), to);
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.status = Some(to);
            session.waiting_reason = outcome.new_waiting_reason;
            session.status_changed_at_unix_ms = Some(now);
            session.last_active_at_unix_ms = now;
            let _ = self.store.save_session(session.clone());
        }
        LifecycleEvent::StatusChanged {
            session_id: session_id.to_string(),
            from,
            to,
            waiting_reason: outcome.new_waiting_reason,
            notify_waiting: outcome.should_notify_waiting,
            cause: outcome.accepted_cause,
        }
    }

    pub fn create_session(&mut self, input: CreateSessionInput) -> Vec<LifecycleEvent> {
        self.create_session_with_issue(input, None)
    }

    pub(crate) fn create_session_with_issue(
        &mut self,
        input: CreateSessionInput,
        linked_issue: Option<CoreIssueLinkRecord>,
    ) -> Vec<LifecycleEvent> {
        let id = input.id.unwrap_or_else(|| Uuid::new_v4().to_string());
        // Starting in Act instead would let the agent edit when the user asked it not to.
        if input.starting_mode == SessionMode::Plan
            && !agent_descriptor(input.agent).supports_plan_mode()
        {
            return vec![LifecycleEvent::OperationFailed {
                operation: "create_session".into(),
                session_id: Some(id),
                message: format!("{} has no Plan mode.", input.agent.display_name()),
            }];
        }
        let now = now_unix_ms();
        let mut working_dir = input.working_directory.clone();
        let mut worktree: Option<CoreWorktreeRecord> = None;

        if input.use_new_worktree {
            let branch = input
                .branch_name
                .filter(|b| !b.trim().is_empty())
                .unwrap_or_else(|| generate_branch_name(input.title.clone(), id.clone()));
            let decision = plan_checkout(
                true,
                input.working_directory.clone(),
                self.config.default_worktree_dir.clone(),
                branch,
            );
            if let CheckoutDecision::CreateWorktree {
                base_path,
                branch,
                destination,
            } = decision
            {
                match create_worktree(&self.git, &base_path, &branch, &destination) {
                    Ok(created) => {
                        working_dir = created.path.clone();
                        worktree = Some(CoreWorktreeRecord {
                            branch_name: created.branch,
                            worktree_path: created.path,
                            base_checkout_path: base_path,
                        });
                    }
                    Err(e) => {
                        return vec![LifecycleEvent::OperationFailed {
                            operation: "create_session".into(),
                            session_id: Some(id),
                            message: e.to_string(),
                        }];
                    }
                }
            }
        }

        let desc = agent_descriptor(input.agent);
        let assigned_id = if matches!(desc.resume, AgentResumeStrategy::Assignable { .. }) {
            Some(Uuid::new_v4().to_string())
        } else {
            None
        };

        let record = CoreSessionRecord {
            share: None,
            shared_from: None,
            share_prompt_dismissed_pr: None,
            id: id.clone(),
            title: input.title,
            goal: input.goal,
            agent: input.agent,
            model: input.model,
            effort: input.effort,
            project_id: input.project_id,
            working_directory: working_dir,
            worktree,
            status: Some(SessionStatus::Working),
            waiting_reason: None,
            status_changed_at_unix_ms: Some(now),
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: input.starting_mode,
            agent_session_id: assigned_id,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue,
            terminal_scrollback: Vec::new(),
            created_at_unix_ms: now,
            last_active_at_unix_ms: now,
            is_unreadable: false,
            unreadable_reason: None,
        };

        if let Err(e) = self.store.save_session(record.clone()) {
            return vec![LifecycleEvent::OperationFailed {
                operation: "create_session".into(),
                session_id: Some(id),
                message: e.to_string(),
            }];
        }

        let mut tracker = SessionStatusTracker::new(true);
        tracker.gate.should_notify(SessionStatus::Working);
        self.trackers.insert(id.clone(), tracker);
        self.statuses.insert(id.clone(), SessionStatus::Working);
        self.sessions.insert(id.clone(), record.clone());

        let mut events = vec![LifecycleEvent::SessionCreated { session: record }];
        if input.auto_start {
            events.extend(self.start_session(&id, 120, 40, false));
        }
        events
    }

    /// Resume observation of an existing tmux pane without ever launching a new agent.
    pub fn reattach_live_session(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        let fail = |message: String| {
            vec![LifecycleEvent::OperationFailed {
                operation: "reattach_session".into(),
                session_id: Some(session_id.into()),
                message,
            }]
        };
        let Some(session) = self.sessions.get(session_id).cloned() else {
            return fail("Session does not exist".into());
        };
        if session.is_unreadable {
            return fail(
                session
                    .unreadable_reason
                    .unwrap_or_else(|| "Session is unreadable".into()),
            );
        }
        let (Some(config), Some(executable)) = (&self.config.tmux, &self.config.tmux_executable)
        else {
            return fail("tmux is not configured".into());
        };
        let name = tmux_session_name(session_id.to_string());
        if !matches!(probe_pane(executable, config, &name), Some(PaneState::Live)) {
            return fail("No live tmux pane exists; restart the session to launch an agent".into());
        }
        let support = Path::new(&self.config.support_dir);
        let prep = prepare_hooks_impl(
            session.agent,
            session_id,
            Path::new(&session.working_directory),
            support,
            &self.config.hook_global_paths,
            true,
        );
        if !prep.ok {
            return fail("Hook setup failed (event directory not writable)".into());
        }
        if !matches!(probe_pane(executable, config, &name), Some(PaneState::Live)) {
            return fail("The tmux pane exited while reattaching".into());
        }
        self.tailers.insert(
            session_id.into(),
            HookTailerState::new(
                event_file_path(session_id, support),
                session.agent,
                prep.tail_start,
            ),
        );
        self.pending_resume_attempt.remove(session_id);
        self.panes.insert(session_id.into(), PaneState::Live);
        let mut events = vec![LifecycleEvent::SessionRestored {
            session_id: session_id.into(),
            reattached: true,
        }];
        events.extend(self.adopt_pi_run(session_id));
        events
    }

    pub fn start_session(
        &mut self,
        session_id: &str,
        cols: u16,
        rows: u16,
        reattaching: bool,
    ) -> Vec<LifecycleEvent> {
        self.start_session_with_goal(session_id, cols, rows, reattaching, true)
    }

    pub(crate) fn start_session_with_goal(
        &mut self,
        session_id: &str,
        cols: u16,
        rows: u16,
        reattaching: bool,
        deliver_goal: bool,
    ) -> Vec<LifecycleEvent> {
        if self
            .session(session_id)
            .is_some_and(|session| session.pending_handoff.is_some())
        {
            return self.handoff_in_progress(session_id);
        }
        self.launch_session(session_id, cols, rows, reattaching, deliver_goal, false)
    }

    fn launch_session(
        &mut self,
        session_id: &str,
        cols: u16,
        rows: u16,
        reattaching: bool,
        deliver_goal: bool,
        force_resume: bool,
    ) -> Vec<LifecycleEvent> {
        let Some(session) = self.sessions.get(session_id).cloned() else {
            return vec![LifecycleEvent::OperationFailed {
                operation: "start_session".into(),
                session_id: Some(session_id.to_string()),
                message: "Session does not exist".into(),
            }];
        };
        if session.is_unreadable {
            return vec![LifecycleEvent::OperationFailed {
                operation: "start_session".into(),
                session_id: Some(session_id.to_string()),
                message: session
                    .unreadable_reason
                    .unwrap_or_else(|| "Session is unreadable".into()),
            }];
        }

        let support_dir = Path::new(&self.config.support_dir);
        let prep = prepare_hooks_impl(
            session.agent,
            session_id,
            Path::new(&session.working_directory),
            support_dir,
            &self.config.hook_global_paths,
            reattaching,
        );
        if !prep.ok {
            return vec![LifecycleEvent::OperationFailed {
                operation: "prepare_hooks".into(),
                session_id: Some(session_id.to_string()),
                message: "Hook setup failed (event directory not writable)".into(),
            }];
        }
        let event_path = event_file_path(session_id, support_dir);
        self.tailers.insert(
            session_id.to_string(),
            HookTailerState::new(event_path.clone(), session.agent, prep.tail_start),
        );
        self.launch_started_ms
            .insert(session_id.to_string(), now_unix_ms());
        // A new launch must not inherit the previous run's resume probation.
        self.pending_resume_attempt.remove(session_id);

        let mut resume_intent = if let Some(aid) = session.agent_session_id.clone() {
            if force_resume || reattaching || session.status != Some(SessionStatus::Working) {
                self.pending_resume_attempt.insert(session_id.to_string());
                ResumeIntent::Resume { id: aid }
            } else {
                let desc = agent_descriptor(session.agent);
                if matches!(desc.resume, AgentResumeStrategy::Assignable { .. }) {
                    ResumeIntent::FreshWithAssignedIdentity { id: aid }
                } else {
                    ResumeIntent::None
                }
            }
        } else {
            ResumeIntent::None
        };

        let Some(tmux_cfg) = self.config.tmux.clone() else {
            return vec![LifecycleEvent::SessionStarted {
                session_id: session_id.to_string(),
                tmux_session: None,
            }];
        };
        let tmux_exe = match &self.config.tmux_executable {
            Some(exe) if !exe.is_empty() && Path::new(exe).exists() => exe.clone(),
            Some(exe) if !exe.is_empty() && !exe.contains('/') => exe.clone(),
            _ => {
                return vec![LifecycleEvent::OperationFailed {
                    operation: "start_session".into(),
                    session_id: Some(session_id.to_string()),
                    message: "tmux executable is missing or unavailable".into(),
                }];
            }
        };

        let tmux_name = tmux_session_name(session_id.to_string());
        if reattaching {
            let live = tmux_list_sessions(tmux_exe.clone(), tmux_cfg.clone()).contains(&tmux_name);
            let dead = live
                && matches!(
                    probe_pane(&tmux_exe, &tmux_cfg, &tmux_name),
                    Some(PaneState::Exited(_))
                );
            if live && !dead {
                self.pending_resume_attempt.remove(session_id);
                self.panes.insert(session_id.into(), PaneState::Live);
                let mut events = vec![LifecycleEvent::SessionRestored {
                    session_id: session_id.to_string(),
                    reattached: true,
                }];
                events.extend(self.adopt_pi_run(session_id));
                return events;
            }
            if dead {
                let _ = tmux_kill_session(tmux_exe.clone(), tmux_cfg.clone(), tmux_name.clone());
            }
        }

        let mut env = self.config.base_environment.clone();
        env.insert(
            EVENT_FILE_ENV_KEY.into(),
            event_path.to_string_lossy().into_owned(),
        );

        // The agent's git runs Flotilla's attribution hooks; never a reason not to launch.
        if let Some(attributed) = crate::git::attribution::environment(
            Path::new(&self.config.support_dir),
            &self.config.settings,
            &session,
            &env,
        ) {
            env = attributed;
        }
        env.remove(handoff::DESTINATION_MARKER);
        if let Some(id) = session
            .agent_session_id
            .as_ref()
            .filter(|_| session.pending_handoff.is_some())
        {
            env.insert(handoff::DESTINATION_MARKER.into(), id.clone());
        }

        let agent_case = session.agent.case_name();
        let configured_path = self
            .config
            .settings
            .agent_overrides
            .paths
            .get(agent_case)
            .cloned()
            .unwrap_or_default();
        let extra_args = self
            .config
            .settings
            .agent_overrides
            .arguments
            .get(agent_case)
            .cloned()
            .unwrap_or_default();
        let hook_args = hook_launch_arguments(session.agent, self.config.support_dir.clone());
        let goal = if !deliver_goal || matches!(resume_intent, ResumeIntent::Resume { .. }) {
            None
        } else {
            Some(session.goal.clone()).filter(|g| !g.trim().is_empty())
        };
        if session.agent == AgentKind::Pi {
            match pi::resume_intent(&session, resume_intent) {
                Ok(intent) => resume_intent = intent,
                Err(message) => return self.pi_restore_failed(session_id, message),
            }
            match self.begin_pi_run(session_id, goal.is_some()) {
                Ok(launch) => env.insert(pi::LAUNCH_ENV_KEY.into(), launch),
                Err(message) => {
                    return vec![LifecycleEvent::OperationFailed {
                        operation: "prepare_hooks".into(),
                        session_id: Some(session_id.to_string()),
                        message,
                    }];
                }
            };
        }

        let mut plan = launch_plan(LaunchRequest {
            agent: session.agent,
            goal,
            model: session.model.clone(),
            effort: session.effort,
            mode: session.starting_mode,
            resume_intent,
            extra_arguments: extra_args,
            configured_path,
            base_environment: env,
            hook_arguments: hook_args,
            session_title: Some(session.title.clone()),
            host_name: self.config.host_name.clone(),
            host_bundle_identifier: self.config.host_bundle_identifier.clone(),
        });
        // Pi's goal waits for its extension to report ready; see `pi.rs`.
        let initial_input = plan.initial_input.clone().filter(|_| session.agent != AgentKind::Pi);

        let conf_file = crate::runtime::tmux::write_tmux_configuration_file(
            tmux_cfg.support_dir.clone(),
            tmux_cfg.lifetime,
        );
        let agent_exe = if !plan.configured_path.is_empty() {
            plan.configured_path
        } else {
            plan.binary_name.clone()
        };
        let agent_exe = if self.config.companion_runtimes.load(Ordering::Relaxed) {
            match super::companion::prepare(
                session.agent,
                session_id,
                agent_exe,
                &plan.binary_name,
                &mut plan.arguments,
                &mut plan.environment,
                Path::new(&self.config.support_dir),
            ) {
                Ok(executable) => executable,
                Err(message) => {
                    return vec![LifecycleEvent::OperationFailed {
                        operation: "start_session".into(),
                        session_id: Some(session_id.to_string()),
                        message: format!("Could not prepare the iPhone companion: {message}"),
                    }];
                }
            }
        } else {
            // A descriptor from an earlier launch names an endpoint that is gone.
            super::companion::cleanup(session_id, Path::new(&self.config.support_dir));
            agent_exe
        };

        let wrap = tmux_wrap(TmuxWrapRequest {
            tmux_executable: Some(tmux_exe.clone()),
            socket_name: tmux_cfg.socket_name.clone(),
            configuration_file: conf_file,
            support_directory: tmux_cfg.support_dir.clone(),
            session_id: session_id.to_string(),
            working_directory: session.working_directory.clone(),
            agent_executable: agent_exe,
            arguments: plan.arguments,
            environment: plan.environment,
            environment_keys_to_unset: Vec::new(),
            bundle_identifier: self.config.host_bundle_identifier.clone(),
        });

        // Convert `new-session -A -D ...` into detached `-d -A -x cols -y rows` for headless Core launches.
        let mut detached_args: Vec<String> = Vec::with_capacity(wrap.arguments.len() + 4);
        let mut injected_size = false;
        let cols_s = cols.to_string();
        let rows_s = rows.to_string();
        for arg in wrap.arguments {
            // Handoff must create a new pane, never attach to an older agent.
            if force_resume && !injected_size && arg == "-A" {
                continue;
            }
            if arg == "-D" && !injected_size {
                detached_args.push("-d".into());
                detached_args.push("-x".into());
                detached_args.push(cols_s.clone());
                detached_args.push("-y".into());
                detached_args.push(rows_s.clone());
                injected_size = true;
            } else {
                detached_args.push(arg);
            }
        }
        let arg_refs: Vec<&str> = detached_args.iter().map(String::as_str).collect();
        match run_tmux(&tmux_exe, &tmux_cfg, &arg_refs, None, 5_000, None) {
            Ok(out) if out.exit_code == 0 => {
                self.panes.insert(session_id.into(), PaneState::Live);
                // Ensure global tmux options match (even if server existed).
                let _ = tmux_configuration_contents(tmux_cfg.lifetime);
                let mut events = if reattaching {
                    vec![LifecycleEvent::SessionRestored {
                        session_id: session_id.to_string(),
                        reattached: false,
                    }]
                } else {
                    vec![LifecycleEvent::SessionStarted {
                        session_id: session_id.to_string(),
                        tmux_session: Some(tmux_name.clone()),
                    }]
                };
                if let Some(input) = initial_input {
                    let text = String::from_utf8_lossy(&input).trim().to_owned();
                    let deadline = std::time::Instant::now() + Duration::from_secs(6);
                    let mut ready = false;
                    while std::time::Instant::now() < deadline {
                        if let Some(screen) =
                            tmux_capture_pane(tmux_exe.clone(), tmux_cfg.clone(), tmux_name.clone())
                        {
                            if codex_composer_ready(&screen) {
                                ready = true;
                                break;
                            }
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    let result = if ready {
                        tmux_deliver_goal(tmux_exe.clone(), tmux_cfg.clone(), tmux_name, text, None)
                            .map_err(|e| format!("{e:?}"))
                    } else {
                        Err("Codex composer was not ready; enter the Plan prompt in the terminal after completing any startup dialog".into())
                    };
                    if let Err(message) = result {
                        events.push(LifecycleEvent::OperationFailed {
                            operation: "deliver_plan".into(),
                            session_id: Some(session_id.into()),
                            message,
                        });
                    }
                }
                events
            }
            Ok(out) => vec![LifecycleEvent::OperationFailed {
                operation: "start_session".into(),
                session_id: Some(session_id.to_string()),
                message: if out.stderr.trim().is_empty() {
                    format!("tmux exited with code {}", out.exit_code)
                } else {
                    out.stderr.trim().to_string()
                },
            }],
            Err(e) => vec![LifecycleEvent::OperationFailed {
                operation: "start_session".into(),
                session_id: Some(session_id.to_string()),
                message: e.to_string(),
            }],
        }
    }

    pub(crate) fn stop_session(
        &mut self,
        session_id: &str,
        including_detached: bool,
    ) -> Vec<LifecycleEvent> {
        if self
            .session(session_id)
            .is_some_and(|session| session.pending_handoff.is_some())
        {
            return self.handoff_in_progress(session_id);
        }
        self.stop_pane(session_id, including_detached)
    }

    fn stop_pane(&mut self, session_id: &str, including_detached: bool) -> Vec<LifecycleEvent> {
        let mut events = Vec::new();
        if including_detached || self.panes.contains_key(session_id) {
            if self.sessions.contains_key(session_id) {
                events.extend(self.capture_scrollback(session_id));
                if events
                    .iter()
                    .any(|e| matches!(e, LifecycleEvent::OperationFailed { .. }))
                {
                    return events;
                }
            }
            if let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) {
                let name = tmux_session_name(session_id.into());
                if !tmux_kill_session(exe.clone(), cfg.clone(), name.clone())
                    && !tmux_kill_session(exe.clone(), cfg.clone(), name)
                {
                    events.push(LifecycleEvent::OperationFailed {
                        operation: "stop_session".into(),
                        session_id: Some(session_id.into()),
                        message: "tmux did not confirm the previous agent stopped".into(),
                    });
                    return events;
                }
            }
        }
        self.panes.remove(session_id);
        self.clear_run(session_id);
        events
    }

    pub(crate) fn deliver_message(&mut self, session_id: &str, text: &str) -> Vec<LifecycleEvent> {
        // Learn about a dialog that opened since the last poll before typing.
        let mut events = self.poll_hooks_if_pi(session_id);
        let fail = |message: String| {
            vec![LifecycleEvent::OperationFailed {
                operation: "deliver_message".into(),
                session_id: Some(session_id.into()),
                message,
            }]
        };
        let text = text.trim();
        if text.is_empty() {
            return fail("The review message is empty.".into());
        }
        if let Some(reason) = self.pi_input_blocker(session_id) {
            events.extend(fail(reason));
            return events;
        }
        let pastes = self.session(session_id).is_some_and(|s| s.agent == AgentKind::Pi);
        let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) else {
            return fail("Reliable message delivery requires a tmux-backed session.".into());
        };
        let name = tmux_session_name(session_id.into());
        if !matches!(self.panes.get(session_id), Some(PaneState::Live))
            || !matches!(probe_pane(exe, cfg, &name), Some(PaneState::Live))
        {
            return fail("The session has no running agent.".into());
        }
        // The worker serializes initial goals, messages and lifecycle commands.
        let sent = if pastes {
            tmux_paste_goal(exe, cfg, &name, text)
        } else {
            tmux_deliver_goal(exe.clone(), cfg.clone(), name, text.into(), None)
        };
        if let Err(error) = sent {
            events.extend(fail(format!("tmux could not submit the message: {error:?}")));
        }
        events
    }

    pub(crate) fn poll_active_sessions(
        &mut self,
        home: &str,
        discover_metadata: bool,
    ) -> Vec<LifecycleEvent> {
        let mut events = Vec::new();
        let ids: Vec<_> = self
            .panes
            .iter()
            .filter(|(_, state)| matches!(state, PaneState::Live))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if self
                .session(&id)
                .is_some_and(|session| session.pending_handoff.is_some())
            {
                continue;
            }
            events.extend(self.poll_hooks(&id));
            let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) else {
                break;
            };
            let name = tmux_session_name(id.clone());
            match probe_pane(exe, cfg, &name) {
                Some(PaneState::Exited(pane_exit)) => {
                    let exit_code = match pane_exit {
                        Some(TmuxPaneExit::Status { code }) => code,
                        _ => 1,
                    };
                    events.extend(
                        self.handle_process_exit_with_details(&id, exit_code, None, pane_exit),
                    );
                }
                Some(PaneState::Live) => {
                    if !self.pi_reports_live(&id) {
                        events.extend(self.poll_screen(&id));
                    }
                    if discover_metadata && !self.title_resolved.contains(&id) {
                        events.extend(self.discover_metadata(&id, Some(home.into()), None, false));
                    }
                }
                None => {}
            }
        }
        events
    }

    fn clear_run(&mut self, session_id: &str) {
        self.tailers.remove(session_id);
        self.pi_runs.remove(session_id);
        self.launch_started_ms.remove(session_id);
        self.live_identity_reported.remove(session_id);
        self.title_resolved.remove(session_id);
        self.pending_resume_attempt.remove(session_id);
    }

    /// Resume observation without relaunching saved agents.
    pub(crate) fn restore_existing_panes(&mut self) -> Vec<LifecycleEvent> {
        let (Some(config), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) else {
            return Vec::new();
        };
        let config = config.clone();
        let exe = exe.clone();
        let names = tmux_list_sessions(exe.clone(), config.clone());
        let mut events = Vec::new();
        for session in self.all_sessions().into_iter().filter(|s| !s.is_unreadable) {
            if session.pending_handoff.is_some() {
                events.extend(self.poll_handoff(&session.id));
                continue;
            }
            let name = tmux_session_name(session.id.clone());
            if !names.contains(&name) {
                continue;
            }
            match probe_pane(&exe, &config, &name) {
                Some(PaneState::Live) => events.extend(self.reattach_live_session(&session.id)),
                Some(PaneState::Exited(exit)) => {
                    let code = match exit {
                        Some(TmuxPaneExit::Status { code }) => code,
                        _ => 1,
                    };
                    events.extend(self.handle_process_exit_with_details(
                        &session.id,
                        code,
                        None,
                        exit,
                    ));
                }
                None => {}
            }
        }
        events
    }

    pub fn restore_all(&mut self) -> Vec<LifecycleEvent> {
        let mut events = self.poll_handoffs();
        let ids: Vec<String> = self
            .sessions
            .values()
            .filter(|s| s.pending_handoff.is_none())
            .filter(|s| !s.is_unreadable)
            .filter(|s| {
                matches!(
                    s.status,
                    None | Some(SessionStatus::Working)
                        | Some(SessionStatus::WaitingForInput)
                        | Some(SessionStatus::ReadyForReview)
                )
            })
            .map(|s| s.id.clone())
            .collect();
        // Restoring always takes the reattach path: `start_session` reattaches a
        // live pane, or relaunches a dead one with `--resume` (never fresh).
        for id in ids {
            events.extend(self.start_session(&id, 120, 40, true));
        }
        events
    }

    pub fn poll_hooks(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        if self.pi_runs.contains_key(session_id) {
            return self.poll_pi(session_id);
        }
        let lines = match self.tailers.get_mut(session_id) {
            Some(tailer) => tailer.poll_once(),
            None => return Vec::new(),
        };
        let mut events = Vec::new();
        for line in lines {
            events.extend(self.apply_hook_line(session_id, line));
        }
        events
    }

    pub fn observe_hook_line(&mut self, session_id: &str, raw_line: &str) -> Vec<LifecycleEvent> {
        let Some(agent) = self.sessions.get(session_id).map(|s| s.agent) else {
            return Vec::new();
        };
        if self.pi_runs.contains_key(session_id) {
            return self.observe_pi_line(session_id, raw_line);
        }
        let parsed = parse_hook_line_ref(raw_line, agent);
        self.apply_hook_line(session_id, parsed)
    }

    fn apply_hook_line(&mut self, session_id: &str, parsed: HookLine) -> Vec<LifecycleEvent> {
        let mut events = Vec::new();
        if let Some(identity) = parsed.identity {
            self.live_identity_reported.insert(session_id.to_string());
            if let Some(session) = self.sessions.get_mut(session_id) {
                if session.pending_handoff.is_none()
                    && !identity.native_session_id.is_empty()
                    && session.agent_session_id.as_deref() != Some(&identity.native_session_id)
                {
                    session.agent_session_id = Some(identity.native_session_id.clone());
                    session.last_active_at_unix_ms = now_unix_ms();
                    let title = session.title.clone();
                    let _ = self.store.save_session(session.clone());
                    events.push(LifecycleEvent::MetadataUpdated {
                        session_id: session_id.to_string(),
                        agent_session_id: Some(identity.native_session_id),
                        title,
                    });
                }
            }
        }
        if let Some(st) = parsed.status {
            let obs = CoreStatusObservation {
                status: st.status,
                waiting_reason: st.waiting_reason,
                cause: Some(st.cause),
                suggests_agent_exit: false,
                ends_turn: false,
            };
            if let Some(ev) = self.observe_status(session_id, obs, CoreObservationSource::Hook) {
                events.push(ev);
            }
        }
        events
    }

    pub fn observe_screen_text(
        &mut self,
        session_id: &str,
        screen_text: &str,
    ) -> Vec<LifecycleEvent> {
        let agent = self.sessions.get(session_id).map(|s| s.agent);
        let Some(obs) = observe_screen(screen_text.to_string(), agent) else {
            return Vec::new();
        };
        let core_obs = CoreStatusObservation {
            status: obs.status,
            waiting_reason: obs.waiting_reason,
            cause: Some(obs.cause),
            suggests_agent_exit: obs.suggests_agent_exit,
            ends_turn: obs.ends_turn,
        };
        self.observe_status(session_id, core_obs, CoreObservationSource::Screen)
            .into_iter()
            .collect()
    }

    pub fn poll_screen(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) else {
            return Vec::new();
        };
        let Some(text) = tmux_capture_pane(
            exe.clone(),
            cfg.clone(),
            tmux_session_name(session_id.to_string()),
        ) else {
            return Vec::new();
        };
        self.observe_screen_text(session_id, &text)
    }

    pub fn observe_app_server(
        &mut self,
        session_id: &str,
        observation: CoreStatusObservation,
        reported_agent_session_id: Option<String>,
    ) -> Vec<LifecycleEvent> {
        let mut events = Vec::new();
        if let Some(aid) = reported_agent_session_id.filter(|s| !s.trim().is_empty()) {
            self.live_identity_reported.insert(session_id.to_string());
            if let Some(session) = self.sessions.get_mut(session_id) {
                if session.pending_handoff.is_none()
                    && session.agent_session_id.as_deref() != Some(aid.as_str())
                {
                    session.agent_session_id = Some(aid.clone());
                    let title = session.title.clone();
                    let _ = self.store.save_session(session.clone());
                    events.push(LifecycleEvent::MetadataUpdated {
                        session_id: session_id.to_string(),
                        agent_session_id: Some(aid),
                        title,
                    });
                }
            }
        }
        if let Some(ev) =
            self.observe_status(session_id, observation, CoreObservationSource::AppServer)
        {
            events.push(ev);
        }
        events
    }

    pub fn discover_metadata(
        &mut self,
        session_id: &str,
        home: Option<String>,
        antigravity_brain: Option<String>,
        allow_cli: bool,
    ) -> Vec<LifecycleEvent> {
        let Some(session) = self.sessions.get(session_id).cloned() else {
            return Vec::new();
        };
        if session.pending_handoff.is_some() {
            return Vec::new();
        }
        let is_active = !matches!(session.status, Some(SessionStatus::Crashed));
        if !should_continue_metadata_discovery(
            session.agent_session_id.is_some(),
            self.title_resolved.contains(session_id),
            self.live_identity_reported.contains(session_id),
            is_active,
        ) {
            return Vec::new();
        }
        let since_ms = discovery_since_ms(
            session.created_at_unix_ms,
            self.launch_started_ms.get(session_id).copied(),
        );
        let Some(meta) = discover_session_metadata(
            session.agent,
            session.agent_session_id.clone(),
            session.working_directory.clone(),
            Some(system_time_from_unix_ms(since_ms)),
            home,
            antigravity_brain,
            allow_cli,
        ) else {
            return Vec::new();
        };

        let mut changed = false;
        let Some(mut_session) = self.sessions.get_mut(session_id) else {
            return Vec::new();
        };
        if mut_session.agent_session_id.is_none() && !meta.id.is_empty() {
            mut_session.agent_session_id = Some(meta.id.clone());
            changed = true;
        }
        if let Some(t) = &meta.title {
            if !t.trim().is_empty() && mut_session.title != *t {
                mut_session.title = t.clone();
                changed = true;
            }
            self.title_resolved.insert(session_id.to_string());
        }
        if changed {
            mut_session.last_active_at_unix_ms = now_unix_ms();
            let updated_id = mut_session.agent_session_id.clone();
            let updated_title = mut_session.title.clone();
            let _ = self.store.save_session(mut_session.clone());
            return vec![LifecycleEvent::MetadataUpdated {
                session_id: session_id.to_string(),
                agent_session_id: updated_id,
                title: updated_title,
            }];
        }
        Vec::new()
    }

    pub fn capture_scrollback(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) else {
            return Vec::new();
        };
        let Some(bytes) = capture_tmux_scrollback(
            exe.clone(),
            cfg.clone(),
            session_id.to_string(),
            Some(TMUX_SCROLLBACK_MAX_BYTES as u32),
        ) else {
            return Vec::new();
        };
        let len = bytes.len();
        if let Err(e) = self
            .store
            .update_scrollback(session_id.to_string(), bytes.clone())
        {
            return vec![LifecycleEvent::OperationFailed {
                operation: "capture_scrollback".into(),
                session_id: Some(session_id.to_string()),
                message: e.to_string(),
            }];
        }
        if let Some(s) = self.sessions.get_mut(session_id) {
            s.terminal_scrollback = bytes;
        }
        vec![LifecycleEvent::ScrollbackCaptured {
            session_id: session_id.to_string(),
            bytes_len: len,
        }]
    }

    pub fn handle_process_exit(
        &mut self,
        session_id: &str,
        exit_code: i32,
        screen_text: Option<String>,
    ) -> Vec<LifecycleEvent> {
        self.handle_process_exit_with_details(
            session_id,
            exit_code,
            screen_text,
            Some(TmuxPaneExit::Status { code: exit_code }),
        )
    }

    fn handle_process_exit_with_details(
        &mut self,
        session_id: &str,
        exit_code: i32,
        screen_text: Option<String>,
        pane_exit: Option<TmuxPaneExit>,
    ) -> Vec<LifecycleEvent> {
        let mut events = self.capture_scrollback(session_id);
        let Some(session) = self.sessions.get(session_id).cloned() else {
            return events;
        };

        let diagnostic_text = screen_text
            .unwrap_or_else(|| String::from_utf8_lossy(&session.terminal_scrollback).into_owned());

        let was_resuming = self.pending_resume_attempt.contains(session_id);
        self.clear_run(session_id);
        if let Some(state) = self.panes.get_mut(session_id) {
            *state = PaneState::Exited(pane_exit.clone());
        }
        let exited = LifecycleEvent::ProcessExited {
            session_id: session_id.into(),
            pane_exit,
        };
        if session.pending_handoff.is_some() {
            if exit_code != 0 {
                events.push(exited);
                events.extend(self.rollback_handoff(
                    session_id,
                    false,
                    "The destination exited during handoff.",
                ));
                return events;
            }
            events.extend(self.finalize_handoff(session_id));
        } else if was_resuming && exit_code != 0 {
            let kind = classify_resume_exit(session.agent, exit_code, &diagnostic_text);
            if can_retry_restore_error(kind) {
                if let Some(s) = self.sessions.get_mut(session_id) {
                    s.agent_session_id = None;
                    let _ = self.store.save_session(s.clone());
                }
                events.push(LifecycleEvent::RestoreRetryFreshRecommended {
                    session_id: session_id.to_string(),
                });
                events.push(exited);
                return events;
            }
        }

        let target = if exit_code == 0 {
            SessionStatus::ReadyForReview
        } else {
            SessionStatus::Crashed
        };
        if let Some(ev) = self.observe_status(
            session_id,
            CoreStatusObservation {
                status: target,
                waiting_reason: None,
                cause: Some(format!("process exited ({exit_code})")),
                suggests_agent_exit: true,
                ends_turn: exit_code == 0,
            },
            CoreObservationSource::Hook,
        ) {
            events.push(ev);
        }
        events.push(exited);
        events
    }

    pub fn restart_session(&mut self, session_id: &str, fresh: bool) -> Vec<LifecycleEvent> {
        let Some(existing) = self.sessions.get(session_id).cloned() else {
            return vec![LifecycleEvent::OperationFailed {
                operation: "restart_session".into(),
                session_id: Some(session_id.to_string()),
                message: "Session does not exist".into(),
            }];
        };
        if existing.is_unreadable {
            return vec![LifecycleEvent::OperationFailed {
                operation: "restart_session".into(),
                session_id: Some(session_id.to_string()),
                message: existing
                    .unreadable_reason
                    .unwrap_or_else(|| "Session is unreadable".into()),
            }];
        }
        if existing.pending_handoff.is_some() {
            return self.handoff_in_progress(session_id);
        }
        let mut events = self.stop_session(session_id, true);
        if events
            .iter()
            .any(|e| matches!(e, LifecycleEvent::OperationFailed { .. }))
        {
            return events;
        }
        let mut updated = self.sessions.get(session_id).unwrap().clone();
        if fresh {
            updated.native_transcript_path = None;
            updated.agent_session_id = if matches!(
                agent_descriptor(updated.agent).resume,
                AgentResumeStrategy::Assignable { .. }
            ) {
                Some(Uuid::new_v4().to_string())
            } else {
                None
            };
        }
        updated.status = Some(SessionStatus::Working);
        updated.waiting_reason = None;
        updated.last_active_at_unix_ms = now_unix_ms();
        updated.status_changed_at_unix_ms = Some(updated.last_active_at_unix_ms);
        if let Err(error) = self.store.save_session(updated.clone()) {
            return vec![LifecycleEvent::OperationFailed {
                operation: "restart_session".into(),
                session_id: Some(session_id.into()),
                message: error.to_string(),
            }];
        }
        self.sessions
            .insert(session_id.to_string(), updated.clone());
        self.statuses
            .insert(session_id.to_string(), SessionStatus::Working);
        self.trackers
            .insert(session_id.to_string(), SessionStatusTracker::new(true));
        events.push(LifecycleEvent::SessionCreated { session: updated });
        events.extend(self.start_session_with_goal(
            session_id,
            120,
            40,
            !fresh && existing.agent_session_id.is_some(),
            false,
        ));
        if events
            .iter()
            .any(|e| matches!(e, LifecycleEvent::OperationFailed { .. }))
            && !events.iter().any(|e| {
                matches!(
                    e,
                    LifecycleEvent::SessionStarted { .. } | LifecycleEvent::SessionRestored { .. }
                )
            })
        {
            events.push(self.transition_direct(session_id, SessionStatus::Crashed));
        }
        events
    }

    pub fn delete_session(
        &mut self,
        session_id: &str,
        remove_wt: Option<bool>,
        delete_branch: Option<bool>,
    ) -> Vec<LifecycleEvent> {
        if self
            .session(session_id)
            .is_some_and(|session| session.pending_handoff.is_some())
        {
            return self.handoff_in_progress(session_id);
        }
        // A failed durable delete must not stop the agent or destroy its worktree.
        if let Err(e) = self.store.delete_session(session_id.to_string()) {
            return vec![LifecycleEvent::OperationFailed {
                operation: "delete_session".into(),
                session_id: Some(session_id.to_string()),
                message: e.to_string(),
            }];
        }
        let mut events = Vec::new();
        let pane_stopped =
            if let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) {
                tmux_kill_session(
                    exe.clone(),
                    cfg.clone(),
                    tmux_session_name(session_id.to_string()),
                )
            } else {
                true
            };
        if pane_stopped {
            cleanup_session_hook_files(session_id.to_string(), self.config.support_dir.clone());
            super::companion::cleanup(session_id, Path::new(&self.config.support_dir));
        } else {
            events.push(LifecycleEvent::OperationFailed {
                operation: "stop_session".into(), session_id: Some(session_id.to_string()),
                message: "Session was deleted, but its tmux pane could not be stopped; hooks and worktree were kept".into(),
            });
        }

        let should_remove_wt = remove_wt.unwrap_or_else(|| {
            self.config.settings.git.worktree_on_session_delete
                == CoreWorktreeOnSessionDelete::Remove
        });
        let should_delete_branch =
            delete_branch.unwrap_or(self.config.settings.git.delete_branch_with_worktree);

        if should_remove_wt && pane_stopped {
            if let Some(session) = self.sessions.get(session_id) {
                if let Some(wt) = &session.worktree {
                    if let Err(e) = remove_worktree(
                        &self.git,
                        &wt.worktree_path,
                        &wt.base_checkout_path,
                        &wt.branch_name,
                        should_delete_branch,
                    ) {
                        if !matches!(e, GitError::CannotRemoveMainWorktree { .. }) {
                            events.push(LifecycleEvent::OperationFailed {
                                operation: "remove_worktree".into(),
                                session_id: Some(session_id.to_string()),
                                message: e.to_string(),
                            });
                        }
                    }
                }
            }
        }

        self.sessions.remove(session_id);
        self.statuses.remove(session_id);
        self.trackers.remove(session_id);
        self.panes.remove(session_id);
        self.clear_run(session_id);
        events.push(LifecycleEvent::SessionDeleted {
            session_id: session_id.to_string(),
        });
        events
    }
}
