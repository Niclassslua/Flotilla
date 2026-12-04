#![forbid(unsafe_code)]
mod api;
mod ui;
include!(concat!(env!("OUT_DIR"), "/fixtures.rs"));
use api::{Action, Request, SessionService, Update};
use flotilla_core::{
    core::Event,
    domain::AgentKind,
    git::{Git, GitChangesSnapshot, GitDiffStat},
    present::{draft::SessionDraft, sidebar::SidebarState},
    store::{CoreProjectRecord, CoreSessionRecord},
};
use flotilla_rune_mvp::terminal::Terminal;
use rune::{AppSpec, Ime, Key, KeyEvent, TextEdit, Tx};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Clone)]
enum Confirmation {
    Delete(String),
    RestartFresh(String),
}
struct AppState {
    service: SessionService,
    fixture: bool,
    live: HashSet<String>,
    terminal: Option<(String, Terminal)>,
    terminal_error: Option<String>,
    sessions: Vec<CoreSessionRecord>,
    selected: Option<String>,
    projects: Vec<CoreProjectRecord>,
    agents: Vec<AgentKind>,
    draft: SessionDraft,
    sidebar: SidebarState,
    assets: Option<ui::Assets>,
    inspector_open: bool,
    show_output: bool,
    picker: Option<&'static str>,
    diff_stats: HashMap<String, GitDiffStat>,
    next_diff: Instant,
    stats_rx: Option<Receiver<HashMap<String, GitDiffStat>>>,
    directory: TextEdit,
    goal: TextEdit,
    search: TextEdit,
    creating: bool,
    ready: bool,
    busy: bool,
    confirmation: Option<Confirmation>,
    message: Option<String>,
    diff: Option<Result<GitChangesSnapshot, String>>,
    diff_rx: Option<Receiver<(String, Result<GitChangesSnapshot, String>)>>,
}
impl Default for AppState {
    fn default() -> Self {
        Self::with_service(SessionService::start())
    }
}
impl AppState {
    fn with_service(service: SessionService) -> Self {
        Self {
            service,
            fixture: false,
            live: HashSet::new(),
            terminal: None,
            terminal_error: None,
            sessions: Vec::new(),
            selected: None,
            projects: Vec::new(),
            agents: Vec::new(),
            draft: SessionDraft::default(),
            sidebar: SidebarState::default(),
            assets: None,
            inspector_open: false,
            show_output: false,
            picker: None,
            diff_stats: HashMap::new(),
            next_diff: Instant::now(),
            stats_rx: None,
            directory: TextEdit::new(""),
            goal: TextEdit::new(""),
            search: TextEdit::new(""),
            creating: false,
            ready: false,
            busy: false,
            confirmation: None,
            message: Some("Opening session storage…".into()),
            diff: None,
            diff_rx: None,
        }
    }
    fn request(&mut self, request: Request) {
        if self.fixture || !self.ready || self.busy {
            return;
        }
        if matches!(request, Request::Restart { .. }) {
            self.terminal = None;
            self.terminal_error = None;
        }
        if matches!(request, Request::Reattach { .. }) {
            if self
                .terminal
                .as_ref()
                .is_some_and(|(_, terminal)| terminal.disconnected())
            {
                self.terminal = None;
            }
            self.terminal_error = None;
        }
        match self.service.send(request) {
            Ok(()) => {
                self.busy = true;
                self.message = Some("Working…".into());
            }
            Err(error) => self.message = Some(error),
        }
    }
    fn create(&mut self) {
        match self.draft.launch(&self.directory.text, &self.goal.text) {
            Ok(input) => self.request(Request::Create(input)),
            Err(error) => self.message = Some(error),
        }
    }

    fn open_create(&mut self, tx: &mut Tx) {
        if self.ready && !self.fixture {
            self.creating = true;
            self.message = None;
            tx.focus("directory", true);
        }
    }
    fn select(&mut self, id: String) {
        self.selected = Some(id.clone());
        self.diff = None;
        self.diff_rx = None;
        self.show_output = false;
        self.terminal = None;
        self.terminal_error = None;
        if self.fixture {
            return;
        }
        self.attach_terminal();
        if let Err(error) = self.service.send(Request::Capture { id: id.clone() }) {
            self.message = Some(error);
        }
        if self.inspector_open {
            self.refresh_diff();
        }
    }

    fn refresh_diff(&mut self) {
        if self.fixture || self.diff_rx.is_some() {
            return;
        }
        if let Some(session) = self
            .sessions
            .iter()
            .find(|s| Some(&s.id) == self.selected.as_ref())
        {
            let id = session.id.clone();
            let path = session.working_directory.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let result = Git::new(None, HashMap::new())
                    .changes(path)
                    .map_err(|e| e.to_string());
                let _ = tx.send((id, result));
            });
            self.diff_rx = Some(rx);
        }
    }
    fn attach_terminal(&mut self) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if !self.live.contains(&id)
            || self
                .terminal
                .as_ref()
                .is_some_and(|(current, _)| current == &id)
        {
            return;
        }
        match Terminal::attach(&id, &self.service.tmux, &self.service.tmux_executable) {
            Ok(terminal) => {
                self.terminal = Some((id, terminal));
                self.terminal_error = None;
            }
            Err(error) => self.terminal_error = Some(error),
        }
    }
    fn apply_update(&mut self, update: Update) {
        match update {
            Update::Ready { sessions, live } => {
                self.sessions = sessions;
                self.live = live;
                if self.fixture {
                    self.selected = self
                        .sessions
                        .iter()
                        .map(|session| &session.id)
                        .min()
                        .cloned();
                }
                if !self.fixture {
                    let path = std::path::Path::new(&self.service.tmux.support_dir);
                    self.sidebar = SidebarState::load(path);
                }
                self.ready = true;
                self.message = None;
            }
            Update::Catalog { projects, agents } => {
                self.projects = projects;
                if !agents.contains(&self.draft.agent) {
                    if let Some(agent) = agents.first() {
                        self.draft.select_agent(*agent);
                    }
                }
                self.agents = agents;
            }
            Update::Fatal(error) => {
                self.ready = false;
                self.busy = false;
                self.message = Some(error);
            }
            Update::Batch {
                action,
                events,
                sessions,
                live,
            } => {
                self.sessions = sessions;
                self.live = live;
                if action
                    .as_ref()
                    .is_some_and(|a| !matches!(a, Action::Capture))
                {
                    self.busy = false;
                }
                let mut created = None;
                let mut deleted = None;
                let mut errors = Vec::new();
                let mut did_start = false;
                let mut restored = false;
                for event in events {
                    match event {
                        Event::SessionCreated { session } if matches!(action, Some(Action::Create)) => created = Some(session.id),
                        Event::SessionStarted { tmux_session: Some(_), .. } => did_start = true,
                        Event::ProcessExited { pane_exit: Some(flotilla_core::runtime::tmux::TmuxPaneExit::Status { code }), .. } => errors.push(format!("Agent exited with status {code}")),
                        Event::SessionRestored { .. } => restored = true,
                        Event::SessionDeleted { session_id } => deleted = Some(session_id),
                        Event::OperationFailed { message, .. } => errors.push(message),
                        Event::RestoreRetryFreshRecommended { .. } => errors.push("The saved agent conversation was not found. Use Restart fresh to begin a new one.".into()),
                        _ => {}
                    }
                }
                if let Some(id) = deleted.as_ref() {
                    if self.selected.as_ref() == Some(id) {
                        self.selected = None;
                        self.terminal = None;
                        self.diff = None;
                        self.diff_rx = None;
                    }
                    self.confirmation = None;
                }
                let success = match action {
                    Some(Action::Create) if created.is_some() && did_start => {
                        Some("Session saved and tmux session started.")
                    }
                    Some(Action::Create) if created.is_some() => {
                        Some("Session saved, but agent launch failed.")
                    }
                    Some(Action::Restart) if did_start || restored => Some("Session restarted."),
                    Some(Action::Reattach) if restored => Some("Session reattached."),
                    Some(Action::Delete) if deleted.is_some() => Some("Session deleted."),
                    _ => None,
                };
                if !errors.is_empty() {
                    let mut messages = Vec::new();
                    if let Some(success) = success {
                        messages.push(success.to_owned());
                    }
                    messages.extend(errors);
                    self.message = Some(messages.join(" "));
                } else if let Some(success) = success {
                    self.message = Some(success.into());
                }
                if let Some(id) = created {
                    self.creating = false;
                    self.select(id);
                }
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|id| !self.live.contains(id))
                {
                    self.terminal = None;
                }
                self.attach_terminal();
            }
        }
    }
}
fn poll(s: &mut AppState, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    loop {
        match s.service.updates.try_recv() {
            Ok(update) => {
                s.apply_update(update);
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                if !s.fixture && (s.ready || s.busy) {
                    s.ready = false;
                    s.busy = false;
                    s.message = Some("Session worker disconnected".into());
                    changed = true;
                }
                break;
            }
        }
    }
    if let Some((_, terminal)) = &mut s.terminal {
        changed |= terminal.poll::<AppState>(tx);
        if terminal.disconnected() && s.terminal_error.is_none() {
            s.terminal_error = Some(
                terminal
                    .error()
                    .unwrap_or("Terminal disconnected")
                    .to_owned(),
            );
            changed = true;
        }
        tx.wake_after(Duration::from_millis(33));
    }
    if let Some(rx) = &s.diff_rx {
        match rx.try_recv() {
            Ok((id, result)) => {
                if s.selected.as_deref() == Some(&id) {
                    s.diff = Some(result);
                }
                s.diff_rx = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.diff = Some(Err("Git worker stopped unexpectedly".into()));
                s.diff_rx = None;
                changed = true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if let Some(rx) = &s.stats_rx {
        match rx.try_recv() {
            Ok(stats) => {
                changed |= s.diff_stats != stats;
                s.diff_stats = stats;
                s.stats_rx = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => s.stats_rx = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if Instant::now() >= s.next_diff {
        s.next_diff = Instant::now() + Duration::from_secs(3);
        if s.ready && !s.fixture && s.stats_rx.is_none() && !s.sessions.is_empty() {
            let paths: Vec<_> = s
                .sessions
                .iter()
                .filter(|session| !session.is_unreadable)
                .map(|session| (session.id.clone(), session.working_directory.clone()))
                .collect();
            let (send, receive) = mpsc::channel();
            s.stats_rx = Some(receive);
            std::thread::spawn(move || {
                let git = Git::new(None, HashMap::new());
                let mut by_path = HashMap::new();
                let stats = paths
                    .into_iter()
                    .filter_map(|(id, path)| {
                        by_path
                            .entry(path.clone())
                            .or_insert_with(|| git.diff_stat(path).ok())
                            .map(|stat| (id, stat))
                    })
                    .collect();
                let _ = send.send(stats);
            });
        }
        if s.inspector_open {
            s.refresh_diff();
        }
    }
    tx.wake_after(Duration::from_millis(100));
    changed
}
fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('n') {
        s.open_create(tx);
        true
    } else if s.creating || s.confirmation.is_some() {
        if matches!(ev.key, Key::Escape) && !s.busy {
            s.creating = false;
            s.picker = None;
            s.confirmation = None;
            return true;
        }
        false
    } else if ev.is_command('w') {
        s.selected = None;
        s.terminal = None;
        s.diff_rx = None;
        s.diff = None;
        true
    } else if ev.is_command('/') || ev.is_command('f') {
        tx.focus("search", true);
        true
    } else if matches!(ev.key, Key::Escape) {
        s.search.clear();
        true
    } else {
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use flotilla_core::{
        domain::{AgentKind, SessionStatus},
        session::lifecycle::SessionRuntimeConfig,
    };

    fn test_state() -> (AppState, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rune-main-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = SessionRuntimeConfig::memory_default(&dir);
        cfg.db_path = dir.join("sessions.sqlite").to_string_lossy().into_owned();
        (
            AppState::with_service(SessionService::start_with_config(cfg)),
            dir,
        )
    }

    #[test]
    fn aligns_changes_without_losing_unpaired_lines() {
        let lines = [" context", "-old", "-extra", "+new", " tail"].map(str::to_owned);
        assert_eq!(
            ui::inspector::side_by_side(&lines),
            vec![
                (" context".into(), " context".into()),
                ("-old".into(), "+new".into()),
                ("-extra".into(), "".into()),
                (" tail".into(), " tail".into())
            ]
        );
    }

    fn test_record(
        id: &str,
        title: &str,
        dir: &std::path::Path,
        status: Option<SessionStatus>,
    ) -> CoreSessionRecord {
        CoreSessionRecord {
            id: id.into(),
            title: title.into(),
            goal: "Goal".into(),
            agent: AgentKind::CodexCli,
            model: None,
            effort: None,
            project_id: None,
            working_directory: dir.to_string_lossy().into_owned(),
            worktree: None,
            status,
            waiting_reason: None,
            status_changed_at_unix_ms: None,
            kanban_column_id: None,
            workflow_stage: None,
            starting_mode: flotilla_core::domain::SessionMode::Act,
            agent_session_id: None,
            native_transcript_path: None,
            pending_handoff: None,
            linked_issue: None,
            terminal_scrollback: Vec::new(),
            created_at_unix_ms: 1000,
            last_active_at_unix_ms: 1000,
            is_unreadable: false,
            unreadable_reason: None,
        }
    }

    #[test]
    fn selection_survives_status_refresh_and_failed_delete_preserves_state() {
        let (mut state, dir) = test_state();
        let s1 = test_record("s1", "First", &dir, Some(SessionStatus::Working));
        let s2 = test_record("s2", "Second", &dir, None);
        state.apply_update(Update::Ready {
            sessions: vec![s1.clone(), s2.clone()],
            live: HashSet::new(),
        });
        state.select("s1".into());
        assert_eq!(state.selected.as_deref(), Some("s1"));

        // Status refresh updates session status without losing selection.
        let mut s1_waiting = s1.clone();
        s1_waiting.status = Some(SessionStatus::WaitingForInput);
        state.apply_update(Update::Batch {
            action: None,
            events: vec![],
            sessions: vec![s1_waiting, s2.clone()],
            live: HashSet::new(),
        });
        assert_eq!(state.selected.as_deref(), Some("s1"));
        assert_eq!(
            state.sessions.iter().find(|s| s.id == "s1").unwrap().status,
            Some(SessionStatus::WaitingForInput)
        );

        // Failed delete surfaces error and preserves selected session.
        state.apply_update(Update::Batch {
            action: Some(Action::Delete),
            events: vec![Event::OperationFailed {
                operation: "delete_session".into(),
                session_id: Some("s1".into()),
                message: "database is locked".into(),
            }],
            sessions: vec![s1, s2],
            live: HashSet::new(),
        });
        assert_eq!(state.selected.as_deref(), Some("s1"));
        assert!(state
            .message
            .as_deref()
            .unwrap_or("")
            .contains("database is locked"));

        // Git diff error remains independent of session selection and terminal error.
        state.diff = Some(Err("not a git repository".into()));
        assert_eq!(state.selected.as_deref(), Some("s1"));
        assert!(state.terminal_error.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
fn on_ime(s: &mut AppState, ime: &Ime, tx: &mut Tx) -> bool {
    if tx.focused() != Some("session-terminal") {
        return false;
    }
    match ime {
        Ime::Commit(text) => {
            if let Some((_, terminal)) = &mut s.terminal {
                terminal.commit_ime(text);
            }
            true
        }
        Ime::Preedit(text, ..) => {
            if let Some((_, terminal)) = &mut s.terminal {
                terminal.set_preedit(text);
            }
            true
        }
        Ime::Enabled | Ime::Disabled => {
            if let Some((_, terminal)) = &mut s.terminal {
                terminal.set_preedit("");
            }
            true
        }
        _ => false,
    }
}

fn main() {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let fixture = if let Some(position) = args.iter().position(|arg| arg == "--fixture") {
        if position + 1 == args.len() {
            eprintln!("--fixture requires a fleet name");
            std::process::exit(2);
        }
        let name = args.remove(position + 1);
        args.remove(position);
        match fixture_bytes(&name)
            .ok_or_else(|| format!("Unknown fleet fixture: {name}"))
            .and_then(flotilla_core::present::fixture::load)
        {
            Ok(fleet) => Some(fleet),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    rune::App::new(AppSpec::<AppState> {
        poll: Some(poll),
        setup: Some(|state, waker| state.assets = Some(ui::Assets::new(waker))),
        fonts: flotilla_rune_mvp::theme::FONTS,
        on_key: Some(on_key),
        ..AppSpec::new("Flotilla", (1280.0, 820.0), AppState::default, ui::view)
    })
    .init(move || match fixture {
        Some(fleet) => {
            let mut state = AppState::with_service(SessionService::fixture(fleet));
            state.fixture = true;
            state
        }
        None => AppState::default(),
    })
    .args(args)
    .on_ime(on_ime)
    .run();
}
