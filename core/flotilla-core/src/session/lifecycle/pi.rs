//! Pi sessions: which process may report, which conversation it holds, and when
//! its first prompt may be typed. The records come from `assets/flotilla-pi.ts`.

use super::*;
use crate::agents::models::parse_effort_raw;
use crate::hooks::config::write_atomic;
use crate::hooks::events::file_identity_of;
use crate::hooks::events::HookTailStart;
use crate::hooks::pi::{PI_RECORD_VERSION, PiRecord, is_pi_trust_dialog};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;

pub(super) const LAUNCH_ENV_KEY: &str = "FLOTILLA_PI_LAUNCH_ID";

/// How long Pi may take to load the extension before the user is told.
const REPORT_TIMEOUT_MS: i64 = 20_000;
/// Pi scans this far for the session header.
const HEADER_SCAN_BYTES: u64 = 1024 * 1024;

/// What Flotilla knows about one running Pi process.
#[derive(Default)]
pub(super) struct PiRun {
    /// Records carrying another id come from a process this one replaced.
    launch: String,
    report_by_ms: i64,
    /// The extension loaded and reported a session.
    reported: bool,
    /// Pi's composer accepts input.
    ready: bool,
    open_prompts: u32,
    pending_goal: Option<String>,
    /// Reported conversation file that Pi hasn't written yet.
    unsaved_file: Option<PathBuf>,
    /// Pi switched to a conversation of another checkout.
    foreign_cwd: Option<String>,
}

/// `--session` for a conversation known to be on disk, `--session-id` for one that
/// never got its first message. Pi starts an empty conversation when a `--session`
/// path is missing, so the file is checked here and a mismatch is an error.
pub(super) fn resume_intent(session: &CoreSessionRecord, intent: ResumeIntent) -> Result<ResumeIntent, String> {
    let Some(id) = session.agent_session_id.clone() else { return Ok(intent) };
    let Some(path) = &session.native_transcript_path else {
        return Ok(ResumeIntent::FreshWithAssignedIdentity { id });
    };
    verify_conversation(Path::new(path), &id, &session.working_directory)?;
    Ok(ResumeIntent::Resume { id: path.clone() })
}

fn verify_conversation(path: &Path, id: &str, working_directory: &str) -> Result<(), String> {
    let shown = path.display();
    let file = File::open(path).map_err(|e| format!("Pi's saved conversation {shown} can't be opened ({e})."))?;
    let header = BufReader::new(file.take(HEADER_SCAN_BYTES))
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok())
        .find(|entry| entry["type"] == "session")
        .ok_or_else(|| format!("{shown} is not a Pi conversation."))?;
    if header["id"] != id {
        return Err(format!("{shown} holds a different Pi conversation."));
    }
    if !header["cwd"].as_str().is_some_and(|cwd| same_directory(cwd, working_directory)) {
        return Err(format!("{shown} belongs to a different checkout."));
    }
    Ok(())
}

fn same_directory(a: &str, b: &str) -> bool {
    let canonical = |p: &str| fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p));
    canonical(a) == canonical(b)
}

/// Pi runs a prompt that starts with `!` as a shell command. A goal is a task,
/// often an issue title written by someone else, so it must never do that.
fn goal_text(goal: &str) -> String {
    let goal = goal.trim();
    if goal.starts_with('!') { format!("Goal: {goal}") } else { goal.to_string() }
}

impl SessionEngine {
    fn pi_event_file(&self, session_id: &str) -> PathBuf {
        event_file_path(session_id, Path::new(&self.config.support_dir))
    }

    /// Starts a new event file for a new process. Returns its launch id.
    pub(super) fn begin_pi_run(&mut self, session_id: &str, has_goal: bool) -> Result<String, String> {
        let launch = Uuid::new_v4().to_string();
        let header = serde_json::json!({
            "flotilla_pi": PI_RECORD_VERSION, "launch": launch, "event": "launch", "goal": has_goal,
        });
        let path = self.pi_event_file(session_id);
        write_atomic(&path, format!("{header}\n").as_bytes(), false)
            .map_err(|_| "Hook setup failed (event directory not writable)".to_string())?;
        self.track_pi_run(session_id, launch.clone());
        Ok(launch)
    }

    fn track_pi_run(&mut self, session_id: &str, launch: String) {
        let path = self.pi_event_file(session_id);
        let start = HookTailStart { offset: 0, file_identity: file_identity_of(&path) };
        self.tailers.insert(session_id.into(), HookTailerState::new(path, AgentKind::Pi, start));
        let run = PiRun { launch, report_by_ms: now_unix_ms() + REPORT_TIMEOUT_MS, ..PiRun::default() };
        self.pi_runs.insert(session_id.into(), run);
    }

    /// Picks up a process that kept running while Flotilla was closed. Its whole
    /// event file is replayed, because Pi may have changed conversation meanwhile;
    /// only the final status is shown.
    pub(super) fn adopt_pi_run(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        if self.session(session_id).is_none_or(|s| s.agent != AgentKind::Pi) {
            return Vec::new();
        }
        let launch = File::open(self.pi_event_file(session_id))
            .ok()
            .and_then(|file| {
                let mut line = String::new();
                BufReader::new(file.take(4096)).read_line(&mut line).ok()?;
                PiRecord::parse(&line)
            })
            .filter(|record| record.event == "launch")
            .map(|record| record.launch)
            .unwrap_or_default();
        self.track_pi_run(session_id, launch);
        let lines = self.tailers.get_mut(session_id).map(HookTailerState::poll_lines).unwrap_or_default();
        let mut events = Vec::new();
        let mut last_status = None;
        for line in lines {
            let (changes, status) = self.apply_pi_line(session_id, &line);
            events.extend(changes);
            last_status = status.or(last_status);
        }
        events.extend(self.observe_pi_status(session_id, last_status));
        events
    }

    pub(super) fn poll_pi(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        let lines = self.tailers.get_mut(session_id).map(HookTailerState::poll_lines).unwrap_or_default();
        let mut events = Vec::new();
        for line in lines {
            events.extend(self.observe_pi_line(session_id, &line));
        }
        events.extend(self.record_saved_file(session_id));
        events.extend(self.send_pending_goal(session_id));
        events.extend(self.report_missing_extension(session_id));
        events
    }

    pub(super) fn poll_hooks_if_pi(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        if self.pi_runs.contains_key(session_id) { self.poll_pi(session_id) } else { Vec::new() }
    }

    pub(super) fn observe_pi_line(&mut self, session_id: &str, line: &str) -> Vec<LifecycleEvent> {
        let (mut events, status) = self.apply_pi_line(session_id, line);
        events.extend(self.observe_pi_status(session_id, status));
        events
    }

    fn observe_pi_status(&mut self, session_id: &str, status: Option<CoreStatusObservation>) -> Option<LifecycleEvent> {
        self.observe_status(session_id, status?, CoreObservationSource::Hook)
    }

    /// The extension is running, so the screen has nothing to add.
    pub(super) fn pi_reports_live(&self, session_id: &str) -> bool {
        self.pi_runs.get(session_id).is_some_and(|run| run.reported)
    }

    /// Why text must not be typed into this session's Pi right now.
    pub(super) fn pi_input_blocker(&self, session_id: &str) -> Option<String> {
        let run = self.pi_runs.get(session_id)?;
        if let Some(cwd) = &run.foreign_cwd {
            Some(format!("Pi is working in {cwd}, not in this session's checkout. Switch it back in the terminal first."))
        } else if run.open_prompts > 0 {
            Some("Pi is waiting for an answer to a dialog. Answer it in the terminal first.".into())
        } else if !run.ready {
            Some("Pi isn't ready for messages. Check its terminal.".into())
        } else {
            None
        }
    }

    fn apply_pi_line(&mut self, session_id: &str, line: &str) -> (Vec<LifecycleEvent>, Option<CoreStatusObservation>) {
        let nothing = (Vec::new(), None);
        let Some(record) = PiRecord::parse(line) else { return nothing };
        let goal = self.session(session_id).map(|s| goal_text(&s.goal)).filter(|g| !g.is_empty());
        let Some(run) = self.pi_runs.get_mut(session_id) else { return nothing };
        if run.launch.is_empty() || record.launch != run.launch {
            return nothing;
        }
        let mut events = Vec::new();
        match record.event.as_str() {
            "launch" => run.pending_goal = goal.filter(|_| record.goal),
            "goal_sent" => run.pending_goal = None,
            "session_start" => {
                run.reported = true;
                run.ready = false;
                run.open_prompts = 0;
            }
            "ready" => run.ready = true,
            "session_shutdown" => run.ready = false,
            "ui_prompt_start" => run.open_prompts += 1,
            "ui_prompt_end" => run.open_prompts = run.open_prompts.saturating_sub(1),
            "agent_start" if run.pending_goal.take().is_some() => events.push(pi_failure(
                session_id,
                "deliver_goal",
                "Pi started on something else first, so the session's goal wasn't sent. Send it from the terminal if you still want it.",
            )),
            _ => {}
        }
        let (prompt_open, goal_pending) = (run.open_prompts > 0, run.pending_goal.is_some());
        if record.cwd.is_some() {
            events.extend(self.adopt_conversation(session_id, &record));
        }
        let mut status = record.status();
        if let Some(observed) = &mut status {
            // A parallel tool finishing doesn't close the dialog in front of it.
            if prompt_open && observed.status != SessionStatus::WaitingForInput {
                return (events, None);
            }
            // Idle, but about to receive the goal.
            if goal_pending && observed.status == SessionStatus::ReadyForReview {
                observed.status = SessionStatus::Working;
            }
        }
        let status = status.map(|s| CoreStatusObservation {
            status: s.status,
            waiting_reason: s.waiting_reason,
            cause: Some(s.cause),
            suggests_agent_exit: false,
            ends_turn: false,
        });
        (events, status)
    }

    /// Points the Flotilla session at the conversation Pi now shows, unless that
    /// conversation belongs to another checkout.
    fn adopt_conversation(&mut self, session_id: &str, record: &PiRecord) -> Vec<LifecycleEvent> {
        let (Some(cwd), Some(native_id)) = (&record.cwd, record.session.as_ref().filter(|id| !id.is_empty())) else {
            return Vec::new();
        };
        let (Some(session), Some(run)) = (self.sessions.get_mut(session_id), self.pi_runs.get_mut(session_id)) else {
            return Vec::new();
        };
        if !same_directory(cwd, &session.working_directory) {
            if run.foreign_cwd.as_ref() == Some(cwd) {
                return Vec::new();
            }
            run.foreign_cwd = Some(cwd.clone());
            run.unsaved_file = None;
            let message = format!(
                "Pi switched to a conversation in {cwd}, but this session's checkout is {}. Flotilla kept the saved conversation and won't send messages until Pi is back.",
                session.working_directory
            );
            return vec![pi_failure(session_id, "pi_checkout", message)];
        }
        run.foreign_cwd = None;
        self.live_identity_reported.insert(session_id.into());

        let mut updated = session.clone();
        if updated.agent_session_id.as_ref() != Some(native_id) {
            updated.agent_session_id = Some(native_id.clone());
            updated.native_transcript_path = None;
        }
        run.unsaved_file = record
            .file
            .as_ref()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && updated.native_transcript_path.as_deref() != path.to_str());
        // What Pi really uses, after clamping or restoring; the user's request may differ.
        if let Some(model) = &record.model {
            updated.model = Some(model.clone());
        }
        if let Some(effort) = record.thinking.as_deref().and_then(parse_effort_raw) {
            updated.effort = Some(effort);
        }
        let changed = updated != *session;
        let mut events = if changed { self.save_session(updated) } else { Vec::new() };
        events.extend(self.record_saved_file(session_id));
        events
    }

    /// Remembers the conversation file once it exists. Until then a relaunch may
    /// safely start over, because nothing was said.
    fn record_saved_file(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        let Some(path) = self.pi_runs.get(session_id).and_then(|run| run.unsaved_file.clone()) else {
            return Vec::new();
        };
        let Some(session) = self.session(session_id) else { return Vec::new() };
        let id = session.agent_session_id.as_deref().unwrap_or_default();
        if verify_conversation(&path, id, &session.working_directory).is_err() {
            return Vec::new();
        }
        let mut updated = session.clone();
        updated.native_transcript_path = Some(path.to_string_lossy().into_owned());
        if let Some(run) = self.pi_runs.get_mut(session_id) {
            run.unsaved_file = None;
        }
        self.save_session(updated)
    }

    fn send_pending_goal(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        if self.pi_input_blocker(session_id).is_some() {
            return Vec::new();
        }
        let path = self.pi_event_file(session_id);
        let (Some(cfg), Some(exe)) = (&self.config.tmux, &self.config.tmux_executable) else { return Vec::new() };
        let Some(run) = self.pi_runs.get_mut(session_id) else { return Vec::new() };
        let Some(goal) = run.pending_goal.take() else { return Vec::new() };
        // Recorded before typing: after a crash in between, a goal that has to be
        // sent by hand is better than one that runs twice.
        let marker = serde_json::json!({"flotilla_pi": PI_RECORD_VERSION, "launch": run.launch, "event": "goal_sent"});
        let sent = OpenOptions::new()
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(format!("{marker}\n").as_bytes()))
            .map_err(|e| e.to_string())
            .and_then(|()| {
                tmux_paste_goal(exe, cfg, &tmux_session_name(session_id.into()), &goal).map_err(|e| format!("{e:?}"))
            });
        match sent {
            Ok(()) => Vec::new(),
            Err(error) => vec![pi_failure(
                session_id,
                "deliver_goal",
                format!("The goal couldn't be sent to Pi ({error}). Enter it in the terminal."),
            )],
        }
    }

    fn report_missing_extension(&mut self, session_id: &str) -> Vec<LifecycleEvent> {
        let now = now_unix_ms();
        let Some(run) = self.pi_runs.get(session_id) else { return Vec::new() };
        if run.reported || now < run.report_by_ms {
            return Vec::new();
        }
        // Pi loads extensions only after the user has answered its trust question.
        let trust_open = self
            .config
            .tmux
            .clone()
            .zip(self.config.tmux_executable.clone())
            .and_then(|(cfg, exe)| tmux_capture_pane(exe, cfg, tmux_session_name(session_id.into())))
            .is_some_and(|screen| is_pi_trust_dialog(&screen));
        let Some(run) = self.pi_runs.get_mut(session_id) else { return Vec::new() };
        if trust_open {
            run.report_by_ms = now + REPORT_TIMEOUT_MS;
            return Vec::new();
        }
        run.report_by_ms = i64::MAX;
        let goal = if run.pending_goal.is_some() { " The goal wasn't sent; enter it in the terminal." } else { "" };
        vec![pi_failure(
            session_id,
            "pi_extension",
            format!("Flotilla's Pi extension hasn't reported. Status comes from the screen, and changes of conversation aren't tracked.{goal}"),
        )]
    }

    /// Keeps the saved identity and leaves starting over to the user.
    pub(super) fn pi_restore_failed(&mut self, session_id: &str, message: String) -> Vec<LifecycleEvent> {
        self.clear_run(session_id);
        let mut events = vec![
            pi_failure(
                session_id,
                "start_session",
                format!("{message} The session still points to it. Bring the file back and restart, or start a new conversation."),
            ),
            LifecycleEvent::RestoreRetryFreshRecommended { session_id: session_id.into() },
        ];
        if self.session(session_id).is_some_and(|s| s.status != Some(SessionStatus::Crashed)) {
            events.push(self.transition_direct(session_id, SessionStatus::Crashed));
        }
        events
    }
}

fn pi_failure(session_id: &str, operation: &str, message: impl Into<String>) -> LifecycleEvent {
    LifecycleEvent::OperationFailed {
        operation: operation.into(),
        session_id: Some(session_id.into()),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        engine: SessionEngine,
        root: PathBuf,
        launch: String,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const ID: &str = "flotilla-session";

    fn fixture(goal: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!("fx-pi-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("repo")).unwrap();
        fs::create_dir_all(root.join("elsewhere")).unwrap();
        let mut engine = SessionEngine::open(SessionRuntimeConfig::memory_default(&root)).unwrap();
        engine.create_session(CreateSessionInput {
            id: Some(ID.into()),
            title: "Pi".into(),
            goal: goal.into(),
            agent: AgentKind::Pi,
            model: None,
            effort: None,
            project_id: None,
            working_directory: root.join("repo").to_string_lossy().into_owned(),
            use_new_worktree: false,
            branch_name: None,
            starting_mode: SessionMode::Act,
            auto_start: false,
        });
        fs::create_dir_all(root.join("hooks")).unwrap();
        let launch = engine.begin_pi_run(ID, !goal.is_empty()).unwrap();
        Fixture { engine, root, launch }
    }

    impl Fixture {
        fn record(&self, event: &str, fields: serde_json::Value) -> String {
            let mut record = serde_json::json!({"flotilla_pi": 1, "launch": self.launch, "event": event});
            record.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            record.to_string()
        }

        fn send(&mut self, event: &str, fields: serde_json::Value) -> Vec<LifecycleEvent> {
            let line = self.record(event, fields);
            self.engine.observe_hook_line(ID, &line)
        }

        fn start(&mut self, session: &str, dir: &str) -> Vec<LifecycleEvent> {
            let file = self.root.join(format!("{session}.jsonl"));
            let cwd = self.root.join(dir);
            self.send("session_start", serde_json::json!({
                "session": session, "file": file, "cwd": cwd, "idle": true,
                "model": "fake/vendor/nested", "thinking": "off",
            }))
        }

        fn write_conversation(&self, session: &str, dir: &str) -> PathBuf {
            let file = self.root.join(format!("{session}.jsonl"));
            let header = serde_json::json!({"type": "session", "version": 3, "id": session, "cwd": self.root.join(dir)});
            fs::write(&file, format!("\nnot json\n{header}\n")).unwrap();
            file
        }

        fn session(&self) -> &CoreSessionRecord {
            self.engine.session(ID).unwrap()
        }
    }

    fn failures(events: &[LifecycleEvent]) -> usize {
        events.iter().filter(|e| matches!(e, LifecycleEvent::OperationFailed { .. })).count()
    }

    #[test]
    fn a_replaced_process_cannot_change_its_successor() {
        let mut f = fixture("");
        let stale = f.record("agent_start", serde_json::json!({}));
        f.launch = f.engine.begin_pi_run(ID, false).unwrap();
        f.send("ready", serde_json::json!({"idle": true}));
        assert_eq!(f.session().status, Some(SessionStatus::ReadyForReview));
        assert!(f.engine.observe_hook_line(ID, &stale).is_empty());
        assert_eq!(f.session().status, Some(SessionStatus::ReadyForReview));
    }

    #[test]
    fn follows_a_new_conversation_and_saves_its_file_once_it_exists() {
        let mut f = fixture("");
        f.start("first", "repo");
        let assigned = f.session().clone();
        assert_eq!(assigned.agent_session_id.as_deref(), Some("first"));
        assert_eq!(assigned.native_transcript_path, None);
        assert_eq!((assigned.model.as_deref(), assigned.effort), (Some("fake/vendor/nested"), Some(AgentEffort::Off)));

        let first = f.write_conversation("first", "repo");
        f.engine.poll_hooks(ID);
        assert_eq!(f.session().native_transcript_path.as_deref(), first.to_str());

        f.start("second", "repo");
        assert_eq!(f.session().agent_session_id.as_deref(), Some("second"));
        assert_eq!(f.session().native_transcript_path, None);
        assert_eq!(f.session().id, ID);
    }

    #[test]
    fn another_checkout_is_reported_and_not_adopted() {
        let mut f = fixture("");
        f.start("mine", "repo");
        f.send("ready", serde_json::json!({"idle": true}));
        assert!(f.engine.pi_input_blocker(ID).is_none());

        assert_eq!(failures(&f.start("theirs", "elsewhere")), 1);
        f.send("ready", serde_json::json!({"idle": true}));
        assert_eq!(f.session().agent_session_id.as_deref(), Some("mine"));
        assert!(f.engine.pi_input_blocker(ID).unwrap().contains("elsewhere"));

        f.start("mine", "repo");
        f.send("ready", serde_json::json!({"idle": true}));
        assert!(f.engine.pi_input_blocker(ID).is_none());
    }

    #[test]
    fn dialogs_hold_input_and_outrank_parallel_tools() {
        let mut f = fixture("");
        f.start("s", "repo");
        f.send("ready", serde_json::json!({"idle": true}));
        f.send("agent_start", serde_json::json!({}));
        f.send("ui_prompt_start", serde_json::json!({"kind": "select"}));
        f.send("tool_end", serde_json::json!({"tool": "bash"}));
        assert_eq!(f.session().status, Some(SessionStatus::WaitingForInput));
        assert!(f.engine.pi_input_blocker(ID).is_some());
        f.send("ui_prompt_end", serde_json::json!({"idle": false}));
        assert_eq!(f.session().status, Some(SessionStatus::Working));
        assert!(f.engine.pi_input_blocker(ID).is_none());
    }

    #[test]
    fn the_goal_waits_for_pi_and_is_dropped_when_the_user_goes_first() {
        let mut f = fixture("!rm -rf /");
        f.engine.poll_hooks(ID); // Flotilla's own launch record
        assert_eq!(f.engine.pi_runs[ID].pending_goal.as_deref(), Some("Goal: !rm -rf /"));
        f.start("s", "repo");
        f.send("ready", serde_json::json!({"idle": true}));
        assert_eq!(f.session().status, Some(SessionStatus::Working));
        assert_eq!(failures(&f.send("agent_start", serde_json::json!({}))), 1);
        assert!(f.engine.pi_runs[ID].pending_goal.is_none());
    }

    #[test]
    fn a_missing_extension_is_reported_once() {
        let mut f = fixture("");
        f.engine.pi_runs.get_mut(ID).unwrap().report_by_ms = 0;
        assert_eq!(failures(&f.engine.poll_hooks(ID)), 1);
        assert_eq!(failures(&f.engine.poll_hooks(ID)), 0);
        assert!(f.engine.pi_input_blocker(ID).is_some());
    }

    #[test]
    fn resume_accepts_only_the_saved_conversation_of_this_checkout() {
        let f = fixture("");
        let mut session = f.session().clone();
        session.agent_session_id = Some("native".into());
        let resume = |session: &CoreSessionRecord| resume_intent(session, ResumeIntent::None);

        assert_eq!(resume(&session), Ok(ResumeIntent::FreshWithAssignedIdentity { id: "native".into() }));

        let path = f.write_conversation("native", "repo");
        session.native_transcript_path = Some(path.to_string_lossy().into_owned());
        assert_eq!(resume(&session), Ok(ResumeIntent::Resume { id: path.to_string_lossy().into_owned() }));

        f.write_conversation("native", "elsewhere");
        assert!(resume(&session).unwrap_err().contains("different checkout"));
        session.agent_session_id = Some("other".into());
        assert!(resume(&session).unwrap_err().contains("different Pi conversation"));
        fs::remove_file(&path).unwrap();
        assert!(resume(&session).unwrap_err().contains("can't be opened"));
    }

    #[test]
    fn plan_mode_is_refused_instead_of_silently_acting() {
        let mut f = fixture("");
        let events = f.engine.create_session(CreateSessionInput {
            id: None, title: "p".into(), goal: "g".into(), agent: AgentKind::Pi, model: None, effort: None,
            project_id: None, working_directory: "/".into(), use_new_worktree: false, branch_name: None,
            starting_mode: SessionMode::Plan, auto_start: false,
        });
        assert_eq!((events.len(), failures(&events)), (1, 1));
    }
}
