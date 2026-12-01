use super::lifecycle::*;
use super::status::*;
use crate::domain::{AgentKind, SessionMode, SessionStatus, SessionWaitingReason};
use crate::hooks::config::event_file_path;
use crate::runtime::locate_executable;
use crate::runtime::tmux::{
    run_tmux, tmux_kill_session, tmux_session_name, TmuxConfig, TmuxServerLifetime,
};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

// MARK: - status.rs tests

#[test]
fn arbiter_structured_event_outranks_stale_screen_ready_until_turn_ends() {
    let mut arbiter = StatusArbiter::new(false);
    let screen_ready = CoreStatusObservation {
        status: SessionStatus::ReadyForReview,
        waiting_reason: None,
        cause: Some("screen: prompt".into()),
        suggests_agent_exit: false,
        ends_turn: false,
    };
    // Guard holds back ReadyForReview before session progresses.
    assert!(arbiter.accept(screen_ready.clone(), CoreObservationSource::Screen).is_none());

    let hook_working = CoreStatusObservation {
        status: SessionStatus::Working,
        waiting_reason: None,
        cause: Some("hook: UserPromptSubmit".into()),
        suggests_agent_exit: false,
        ends_turn: false,
    };
    assert!(arbiter.accept(hook_working, CoreObservationSource::Hook).is_some());

    // Screen redraw still showing prompt cannot override pending hook Working.
    assert!(arbiter.accept(screen_ready, CoreObservationSource::Screen).is_none());

    // Screen signal with ends_turn = true clears pending structured status.
    let screen_exit = CoreStatusObservation {
        status: SessionStatus::ReadyForReview,
        waiting_reason: None,
        cause: Some("screen: dead pane".into()),
        suggests_agent_exit: true,
        ends_turn: true,
    };
    assert!(arbiter.accept(screen_exit, CoreObservationSource::Screen).is_some());
}

#[test]
fn arbiter_rejects_disagreeing_screen_waiting_reason() {
    let mut arbiter = StatusArbiter::new(true);
    let hook_plan = CoreStatusObservation {
        status: SessionStatus::WaitingForInput,
        waiting_reason: Some(SessionWaitingReason::PlanApproval),
        cause: Some("hook: ExitPlanMode".into()),
        suggests_agent_exit: false,
        ends_turn: false,
    };
    assert!(arbiter.accept(hook_plan, CoreObservationSource::Hook).is_some());

    let screen_perm = CoreStatusObservation {
        status: SessionStatus::WaitingForInput,
        waiting_reason: Some(SessionWaitingReason::Permission),
        cause: Some("screen: y/n".into()),
        suggests_agent_exit: false,
        ends_turn: false,
    };
    assert!(arbiter.accept(screen_perm, CoreObservationSource::Screen).is_none());
}

#[test]
fn waiting_notification_gate_fires_only_on_rising_edge() {
    let mut gate = WaitingNotificationGate::default();
    assert!(!gate.should_notify(SessionStatus::Working));
    assert!(gate.should_notify(SessionStatus::WaitingForInput));
    assert!(!gate.should_notify(SessionStatus::WaitingForInput));
    assert!(!gate.should_notify(SessionStatus::ReadyForReview));
    assert!(gate.should_notify(SessionStatus::WaitingForInput));
}

#[test]
fn coordinator_preserves_waiting_reason_when_followup_waiting_has_none() {
    let coord = CoreStatusCoordinator::new();
    coord.ensure_session("s1".into(), true);

    let first = coord.observe(
        "s1".into(),
        Some(SessionStatus::Working),
        None,
        CoreStatusObservation {
            status: SessionStatus::WaitingForInput,
            waiting_reason: Some(SessionWaitingReason::Permission),
            cause: Some("hook: PermissionRequest".into()),
            suggests_agent_exit: false,
            ends_turn: false,
        },
        CoreObservationSource::Hook,
    );
    assert!(first.status_changed);
    assert!(first.should_notify_waiting);
    assert_eq!(first.new_waiting_reason, Some(SessionWaitingReason::Permission));

    // Reasonless screen WaitingForInput is rejected when structured permission reason is active,
    // while a reasonless structured hook preserves existing waiting reason.
    let screen_blocked = coord.observe(
        "s1".into(),
        Some(SessionStatus::WaitingForInput),
        Some(SessionWaitingReason::Permission),
        CoreStatusObservation {
            status: SessionStatus::WaitingForInput,
            waiting_reason: None,
            cause: Some("screen".into()),
            suggests_agent_exit: false,
            ends_turn: false,
        },
        CoreObservationSource::Screen,
    );
    assert!(!screen_blocked.accepted);

    let hook_followup = coord.observe(
        "s1".into(),
        Some(SessionStatus::WaitingForInput),
        Some(SessionWaitingReason::Permission),
        CoreStatusObservation {
            status: SessionStatus::WaitingForInput,
            waiting_reason: None,
            cause: Some("hook: Notification".into()),
            suggests_agent_exit: false,
            ends_turn: false,
        },
        CoreObservationSource::Hook,
    );
    assert!(hook_followup.accepted);
    assert!(!hook_followup.status_changed);
    assert!(!hook_followup.should_notify_waiting);
}

// MARK: - B12 restore policy tests

#[test]
fn b12_only_explicit_missing_conversation_with_nonzero_exit_retries_fresh() {
    assert!(is_missing_conversation_output(
        AgentKind::ClaudeCode,
        1,
        "No conversation found with session ID: abc-123".into(),
    ));
    assert!(is_missing_conversation_output(
        AgentKind::CodexCli,
        1,
        "Error: No saved session found with ID xyz".into(),
    ));
    assert!(is_missing_conversation_output(
        AgentKind::OpenCode,
        1,
        "Session not found: ses_999".into(),
    ));
    assert!(is_missing_conversation_output(
        AgentKind::OpenCode,
        1,
        "Invalid session ID: bad".into(),
    ));

    // Exit code 0 never triggers resume clearing.
    assert!(!is_missing_conversation_output(
        AgentKind::ClaudeCode,
        0,
        "No conversation found with session ID: abc-123".into(),
    ));
    // Unrelated crashes / auth failures preserve agent_session_id.
    assert!(!is_missing_conversation_output(
        AgentKind::ClaudeCode,
        1,
        "Authentication failed: invalid API key".into(),
    ));
    assert!(!is_missing_conversation_output(
        AgentKind::Antigravity,
        1,
        "No conversation found with session ID: abc".into(),
    ));
    assert!(!is_missing_conversation_output(
        AgentKind::CursorAgent,
        1,
        "No conversation found with session ID: abc".into(),
    ));

    assert!(can_retry_restore_error(RestoreFailureKind::MissingConversation));
    assert!(!can_retry_restore_error(RestoreFailureKind::BinaryMissing));
    assert!(!can_retry_restore_error(RestoreFailureKind::FolderAccessDenied));
    assert!(!can_retry_restore_error(RestoreFailureKind::PtyStartFailed));
    assert!(!can_retry_restore_error(RestoreFailureKind::Cancelled));
    assert!(!can_retry_restore_error(RestoreFailureKind::ConversationAlreadyActive));
    assert!(!can_retry_restore_error(RestoreFailureKind::OtherCrash));
}

#[test]
fn b12_engine_clears_agent_session_id_only_on_missing_conversation_exit() {
    let dir = temp_dir("flotilla-b12");
    let mut cfg = SessionRuntimeConfig::memory_default(&dir);
    cfg.tmux = None;
    let mut engine = SessionEngine::open(cfg).unwrap();

    let created = engine.create_session(CreateSessionInput {
        id: Some("11111111-1111-1111-1111-111111111111".into()),
        title: "Resume Test".into(),
        goal: "test".into(),
        agent: AgentKind::CodexCli,
        model: None,
        effort: None,
        project_id: None,
        working_directory: dir.to_string_lossy().into_owned(),
        use_new_worktree: false,
        branch_name: None,
        starting_mode: SessionMode::Act,
        auto_start: false,
    });
    assert!(matches!(created.first(), Some(LifecycleEvent::SessionCreated { .. })));

    // Simulate discovered Codex thread id + crash before next restart.
    engine.observe_app_server(
        "11111111-1111-1111-1111-111111111111",
        CoreStatusObservation {
            status: SessionStatus::WaitingForInput,
            waiting_reason: None,
            cause: Some("turn complete".into()),
            suggests_agent_exit: false,
            ends_turn: true,
        },
        Some("thread-keep-me".into()),
    );
    assert_eq!(
        engine.session("11111111-1111-1111-1111-111111111111").unwrap().agent_session_id.as_deref(),
        Some("thread-keep-me")
    );

    // Restoring while simulating a transient crash (non-missing-conversation) MUST keep thread-keep-me.
    let _ = engine.start_session("11111111-1111-1111-1111-111111111111", 80, 24, true);
    let crash_events = engine.handle_process_exit(
        "11111111-1111-1111-1111-111111111111",
        1,
        Some("network timeout contacting backend".into()),
    );
    assert!(crash_events.iter().all(|e| !matches!(e, LifecycleEvent::RestoreRetryFreshRecommended { .. })));
    assert_eq!(
        engine.session("11111111-1111-1111-1111-111111111111").unwrap().agent_session_id.as_deref(),
        Some("thread-keep-me")
    );

    // Now simulate an explicit missing-conversation exit during restore: clears id and recommends fresh retry.
    let _ = engine.start_session("11111111-1111-1111-1111-111111111111", 80, 24, true);
    let missing_events = engine.handle_process_exit(
        "11111111-1111-1111-1111-111111111111",
        1,
        Some("Error: No saved session found with ID thread-keep-me".into()),
    );
    assert!(missing_events.iter().any(|e| matches!(e, LifecycleEvent::RestoreRetryFreshRecommended { .. })));
    assert_eq!(engine.session("11111111-1111-1111-1111-111111111111").unwrap().agent_session_id, None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn fresh_restart_does_not_inherit_pending_resume_failure() {
    let dir = temp_dir("flotilla-fresh-restart");
    let mut engine = SessionEngine::open(SessionRuntimeConfig::memory_default(&dir)).unwrap();
    let id = Uuid::new_v4().to_string();
    engine.create_session(CreateSessionInput {
        id: Some(id.clone()), title: "restart".into(), goal: "goal".into(),
        agent: AgentKind::CodexCli, model: None, effort: None, project_id: None,
        working_directory: dir.to_string_lossy().into_owned(), use_new_worktree: false,
        branch_name: None, starting_mode: SessionMode::Act, auto_start: false,
    });
    engine.observe_app_server(&id, CoreStatusObservation {
        status: SessionStatus::WaitingForInput, waiting_reason: None, cause: None,
        suggests_agent_exit: false, ends_turn: true,
    }, Some("thread-before-restart".into()));
    engine.start_session(&id, 80, 24, true);
    engine.restart_session(&id, true);
    let events = engine.handle_process_exit(&id, 1, Some("No saved session found with ID".into()));
    assert!(!events.iter().any(|e| matches!(e, LifecycleEvent::RestoreRetryFreshRecommended { .. })));
    assert_eq!(engine.session(&id).unwrap().status, Some(SessionStatus::Crashed));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reattach_without_tmux_never_reports_a_new_launch() {
    let dir = temp_dir("flotilla-reattach-only");
    let mut engine = SessionEngine::open(SessionRuntimeConfig::memory_default(&dir)).unwrap();
    let id = Uuid::new_v4().to_string();
    engine.create_session(CreateSessionInput {
        id: Some(id.clone()), title: "reattach".into(), goal: "goal".into(), agent: AgentKind::CodexCli,
        model: None, effort: None, project_id: None, working_directory: dir.to_string_lossy().into_owned(),
        use_new_worktree: false, branch_name: None, starting_mode: SessionMode::Act, auto_start: false,
    });
    let events = engine.reattach_live_session(&id);
    assert!(events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { .. })));
    assert!(!events.iter().any(|e| matches!(e, LifecycleEvent::SessionStarted { .. } | LifecycleEvent::SessionRestored { .. })));
    assert_eq!(engine.all_sessions().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn failed_restart_does_not_leave_session_working() {
    let dir = temp_dir("flotilla-restart-failure");
    let mut cfg = SessionRuntimeConfig::memory_default(&dir);
    cfg.tmux = Some(TmuxConfig { socket_name: format!("test-{}", Uuid::new_v4().simple()),
        support_dir: dir.to_string_lossy().into_owned(), lifetime: TmuxServerLifetime::Daemon,
        fallback_if_unavailable: false, tmux_tmp_dir: None });
    cfg.tmux_executable = Some(dir.join("missing-tmux").to_string_lossy().into_owned());
    let mut engine = SessionEngine::open(cfg).unwrap();
    let id = Uuid::new_v4().to_string();
    engine.create_session(CreateSessionInput {
        id: Some(id.clone()), title: "restart".into(), goal: "goal".into(), agent: AgentKind::CodexCli,
        model: None, effort: None, project_id: None, working_directory: dir.to_string_lossy().into_owned(),
        use_new_worktree: false, branch_name: None, starting_mode: SessionMode::Act, auto_start: false,
    });
    let events = engine.restart_session(&id, false);
    assert!(events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { .. })));
    assert_eq!(engine.session(&id).unwrap().status, Some(SessionStatus::Crashed));
    let _ = fs::remove_dir_all(&dir);
}

// MARK: - B19 / B20 / B23 tests

#[test]
fn b19_and_b20_engine_uses_injected_support_dir_and_launch_started_at_bound() {
    let dir = temp_dir("flotilla-b19-b20");
    let custom_support = dir.join("custom-support");
    let fake_home = dir.join("fake-home");
    let wt_dir = dir.join("wt");
    fs::create_dir_all(&custom_support).unwrap();
    fs::create_dir_all(&wt_dir).unwrap();

    // Write an older Claude transcript BEFORE launch_started_at, inside same cwd.
    let encoded_cwd = wt_dir
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>();
    let claude_proj = fake_home.join(".claude/projects").join(encoded_cwd);
    fs::create_dir_all(&claude_proj).unwrap();

    let sid = "22222222-2222-2222-2222-222222222222";
    let mut cfg = SessionRuntimeConfig::memory_default(&custom_support);
    cfg.tmux = None;
    let mut engine = SessionEngine::open(cfg).unwrap();
    engine.create_session(CreateSessionInput {
        id: Some(sid.into()),
        title: "Init".into(),
        goal: "g".into(),
        agent: AgentKind::CodexCli,
        model: None,
        effort: None,
        project_id: None,
        working_directory: wt_dir.to_string_lossy().into_owned(),
        use_new_worktree: false,
        branch_name: None,
        starting_mode: SessionMode::Act,
        auto_start: false,
    });

    // Ensure hook preparation writes into custom_support, not ~/Library/Application Support.
    engine.start_session(sid, 80, 24, false);
    assert!(event_file_path(sid, &custom_support).exists(), "event file must live in injected support_dir");

    // B20: launch_started_at clamps discovery_since_ms when launch happens after created_at.
    assert_eq!(discovery_since_ms(1_000, Some(5_000)), 5_000);
    assert_eq!(discovery_since_ms(5_000, Some(1_000)), 5_000);
    assert_eq!(discovery_since_ms(5_000, None), 5_000);

    // B23: once hook/app-server delivers native identity, polling stops.
    assert!(should_continue_metadata_discovery(false, false, false, true));
    assert!(should_continue_metadata_discovery(true, false, false, true));
    assert!(!should_continue_metadata_discovery(true, false, true, true));
    assert!(!should_continue_metadata_discovery(true, true, false, true));
    assert!(!should_continue_metadata_discovery(false, false, false, false));

    let _ = fs::remove_dir_all(&dir);
}

// MARK: - B13 / B14 / B15 tmux scrollback capture tests

#[test]
fn b13_b14_b15_truncate_scrollback_preserves_utf8_tail_and_tmux_capture_works() {
    let s = "αβγδεζηθ";
    let tail = truncate_scrollback_tail(s.as_bytes().to_vec(), 5);
    assert!(std::str::from_utf8(&tail).is_ok());

    let Some(tmux_exe) = locate_executable("tmux".into(), None, None, Vec::new()) else {
        return; // skip only if binary truly missing from host
    };
    let short_id = &Uuid::new_v4().simple().to_string()[..8];
    let tmp_dir = PathBuf::from(format!("/tmp/ft-{short_id}"));
    fs::create_dir_all(&tmp_dir).unwrap();
    let cfg = TmuxConfig {
        socket_name: format!("ft-{short_id}"),
        support_dir: tmp_dir.to_string_lossy().into_owned(),
        lifetime: TmuxServerLifetime::Daemon,
        fallback_if_unavailable: false,
        tmux_tmp_dir: Some(tmp_dir.to_string_lossy().into_owned()),
    };
    let sid = Uuid::new_v4().to_string();
    let tname = tmux_session_name(sid.clone());
    // Launch a real tmux session printing an ANSI red marker and keeping pane alive.
    let out = crate::runtime::tmux::run_tmux(
        &tmux_exe,
        &cfg,
        &[
            "new-session",
            "-d",
            "-s",
            &tname,
            "-x",
            "80",
            "-y",
            "24",
            "sh",
            "-c",
            "printf '\\033[31mHELLO_B14\\033[0m\\n'; sleep 3",
        ],
        None,
        5_000,
        None,
    )
    .unwrap();
    assert_eq!(out.exit_code, 0, "tmux start failed: {}", out.stderr);

    std::thread::sleep(Duration::from_millis(300));
    let captured = capture_tmux_scrollback(tmux_exe.clone(), cfg.clone(), sid, None)
        .expect("tmux capture_scrollback should return bytes");
    let text = String::from_utf8_lossy(&captured);
    assert!(text.contains("HELLO_B14"), "captured scrollback missing output: {text}");
    assert!(text.contains("\x1b[31m"), "captured -e scrollback missing ANSI sequence: {text:?}");

    let _ = tmux_kill_session(tmux_exe.clone(), cfg.clone(), tname);
    let _ = run_tmux(&tmux_exe, &cfg, &["kill-server"], None, 2_000, None);
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn b13_non_tmux_engine_does_not_persist_fake_scrollback() {
    let dir = temp_dir("flotilla-b13-nontmux");
    let mut cfg = SessionRuntimeConfig::memory_default(&dir);
    cfg.tmux = None;
    let mut engine = SessionEngine::open(cfg).unwrap();
    let sid = "33333333-3333-3333-3333-333333333333";
    engine.create_session(CreateSessionInput {
        id: Some(sid.into()),
        title: "NoTmux".into(),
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
    });
    let cap_events = engine.capture_scrollback(sid);
    assert!(cap_events.is_empty());
    assert!(engine.session(sid).unwrap().terminal_scrollback.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

struct TestTmuxCleanup { exe: String, config: TmuxConfig, dir: PathBuf }
impl Drop for TestTmuxCleanup {
    fn drop(&mut self) {
        let _ = run_tmux(&self.exe, &self.config, &["kill-server"], None, 2_000, None);
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn restart_replaces_live_pane_and_resumes_discovered_session() {
    use std::os::unix::fs::PermissionsExt;
    let Some(tmux) = locate_executable("tmux".into(), None, None, vec![]) else { return };
    let dir = temp_dir("flotilla-restart");
    let script = dir.join("codex"); let log = dir.join("launches");
    fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'; sleep 30\n", log.display())).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let mut cfg = SessionRuntimeConfig::memory_default(&dir);
    let tmux_cfg = TmuxConfig { socket_name: format!("test-{}", Uuid::new_v4().simple()), support_dir: dir.to_string_lossy().into_owned(), lifetime: TmuxServerLifetime::Daemon, fallback_if_unavailable: false, tmux_tmp_dir: None };
    let _cleanup = TestTmuxCleanup { exe: tmux.clone(), config: tmux_cfg.clone(), dir: dir.clone() };
    cfg.tmux = Some(tmux_cfg.clone()); cfg.tmux_executable = Some(tmux.clone());
    cfg.settings.agent_overrides.paths.insert("codexCLI".into(), script.to_string_lossy().into_owned());
    let mut engine = SessionEngine::open(cfg).unwrap(); let id = Uuid::new_v4().to_string();
    let events = engine.create_session(CreateSessionInput { id: Some(id.clone()), title: "restart".into(), goal: "goal".into(), agent: AgentKind::CodexCli, model: None, effort: None, project_id: None, working_directory: dir.to_string_lossy().into_owned(), use_new_worktree: false, branch_name: None, starting_mode: SessionMode::Act, auto_start: true });
    assert!(events.iter().any(|e| matches!(e, LifecycleEvent::SessionStarted { tmux_session: Some(_), .. })));
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !log.exists() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(25)); }
    let screen = crate::runtime::tmux::tmux_capture_pane(tmux.clone(), tmux_cfg.clone(), tmux_session_name(id.clone()));
    engine.observe_app_server(&id, CoreStatusObservation { status: SessionStatus::WaitingForInput, waiting_reason: None, cause: None, suggests_agent_exit: false, ends_turn: true }, Some("thread-restart".into()));
    let restored = engine.start_session(&id, 80, 24, true);
    assert!(restored.iter().any(|e| matches!(e, LifecycleEvent::SessionRestored { reattached: true, .. })));
    let exit = engine.handle_process_exit(&id, 1, Some("No saved session found with ID".into()));
    assert!(!exit.iter().any(|e| matches!(e, LifecycleEvent::RestoreRetryFreshRecommended { .. })), "reattaching a live pane is not a new resume attempt");
    let events = engine.restart_session(&id, false);
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while fs::read_to_string(&log).unwrap_or_default().lines().count() < 2 && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(25)); }
    let launches = fs::read_to_string(&log).unwrap_or_default();
    assert!(!events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { .. })), "{events:?}");
    assert_eq!(launches.lines().count(), 2, "restart must launch a new process: {launches}; screen {screen:?}");
    assert!(launches.lines().last().unwrap().contains("resume thread-restart"));
    assert_eq!(engine.session(&id).unwrap().status, Some(SessionStatus::Working));
}

#[test]
fn codex_plan_is_delivered_after_composer_appears() {
    use std::os::unix::fs::PermissionsExt;
    let Some(tmux) = locate_executable("tmux".into(), None, None, vec![]) else { return };
    let dir = temp_dir("flotilla-plan"); let script = dir.join("codex"); let input = dir.join("input");
    fs::write(&script, format!("#!/bin/sh\nprintf '› \\n? for shortcuts\\n'; IFS= read -r line; printf '%s' \"$line\" > '{}'; sleep 30\n", input.display())).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let mut cfg = SessionRuntimeConfig::memory_default(&dir);
    let tmux_cfg = TmuxConfig { socket_name: format!("test-{}", Uuid::new_v4().simple()), support_dir: dir.to_string_lossy().into_owned(), lifetime: TmuxServerLifetime::Daemon, fallback_if_unavailable: false, tmux_tmp_dir: None };
    let _cleanup = TestTmuxCleanup { exe: tmux.clone(), config: tmux_cfg.clone(), dir: dir.clone() };
    cfg.tmux = Some(tmux_cfg.clone()); cfg.tmux_executable = Some(tmux.clone());
    cfg.settings.agent_overrides.paths.insert("codexCLI".into(), script.to_string_lossy().into_owned());
    let mut engine = SessionEngine::open(cfg).unwrap(); let id = Uuid::new_v4().to_string();
    let events = engine.create_session(CreateSessionInput { id: Some(id.clone()), title: "plan".into(), goal: "inspect code".into(), agent: AgentKind::CodexCli, model: None, effort: None, project_id: None, working_directory: dir.to_string_lossy().into_owned(), use_new_worktree: false, branch_name: None, starting_mode: SessionMode::Plan, auto_start: true });
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !input.exists() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(25)); }
    let delivered = fs::read_to_string(&input).unwrap_or_default();
    assert!(!events.iter().any(|e| matches!(e, LifecycleEvent::OperationFailed { .. })), "{events:?}");
    assert_eq!(delivered, "/plan inspect code");
}
