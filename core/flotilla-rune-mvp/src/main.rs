#![forbid(unsafe_code)]
mod api;
use api::{Action, Request, SessionService, Update};
use flotilla_rune_mvp::terminal::Terminal;
use flotilla_core::{domain::SessionStatus, git::{FileDiff, Git, GitChangesSnapshot}, session::lifecycle::LifecycleEvent, store::CoreSessionRecord};
use rune::{col, row, text, text_input, tok, AppSpec, Cx, El, Ime, Key, KeyEvent, TextEdit, Tx};
use std::{collections::{HashMap, HashSet}, sync::mpsc::{self, Receiver}, time::Duration};

#[derive(Clone)]
enum Confirmation { Delete(String), RestartFresh(String) }
struct AppState {
    service: SessionService,
    live: HashSet<String>,
    terminal: Option<(String, Terminal)>,
    terminal_error: Option<String>,
    sessions: Vec<CoreSessionRecord>,
    selected: Option<String>,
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
        Self { service, live: HashSet::new(), terminal: None, terminal_error: None, sessions: Vec::new(), selected: None,
            directory: TextEdit::new(""), goal: TextEdit::new(""), search: TextEdit::new(""),
            creating: false, ready: false, busy: false, confirmation: None,
            message: Some("Opening session storage…".into()), diff: None, diff_rx: None }
    }
    fn request(&mut self, request: Request) {
        if !self.ready || self.busy { return; }
        if matches!(request, Request::Restart { .. }) { self.terminal = None; self.terminal_error = None; }
        if matches!(request, Request::Reattach { .. }) { self.terminal_error = None; }
        match self.service.send(request) {
            Ok(()) => { self.busy = true; self.message = Some("Working…".into()); }
            Err(error) => self.message = Some(error),
        }
    }
    fn create(&mut self) {
        let directory = self.directory.text.trim().to_owned();
        let goal = self.goal.text.trim().to_owned();
        if directory.is_empty() || goal.is_empty() {
            self.message = Some("Enter an existing directory and a goal.".into());
            return;
        }
        self.request(Request::Create { directory, goal });
    }
    fn select(&mut self, id: String) {
        self.selected = Some(id.clone());
        self.diff = None;
        self.terminal = None;
        self.terminal_error = None;
        self.attach_terminal();
        if let Err(error) = self.service.send(Request::Capture { id: id.clone() }) { self.message = Some(error); }
        if let Some(session) = self.sessions.iter().find(|s| s.id == id) {
            let path = session.working_directory.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let result = Git::new(None, HashMap::new()).changes(path).map_err(|e| e.to_string());
                let _ = tx.send((id, result));
            });
            self.diff_rx = Some(rx);
        }
    }
    fn attach_terminal(&mut self) {
        let Some(id) = self.selected.clone() else { return };
        if !self.live.contains(&id) || self.terminal.as_ref().is_some_and(|(current, _)| current == &id) { return; }
        match Terminal::attach(&id, &self.service.tmux, &self.service.tmux_executable) {
            Ok(terminal) => { self.terminal = Some((id, terminal)); self.terminal_error = None; }
            Err(error) => self.terminal_error = Some(error),
        }
    }
    fn apply_update(&mut self, update: Update) {
        match update {
            Update::Ready { sessions, live } => { self.sessions = sessions; self.live = live; self.ready = true; self.message = None; }
            Update::Fatal(error) => { self.ready = false; self.busy = false; self.message = Some(error); }
            Update::Batch { action, events, sessions, live } => {
                self.sessions = sessions;
                self.live = live;
                if action.as_ref().is_some_and(|a| !matches!(a, Action::Capture)) { self.busy = false; }
                let mut created = None;
                let mut deleted = None;
                let mut errors = Vec::new();
                let mut did_start = false;
                let mut restored = false;
                for event in events {
                    match event {
                        LifecycleEvent::SessionCreated { session } => created = Some(session.id),
                        LifecycleEvent::SessionStarted { tmux_session: Some(_), .. } => did_start = true,
                        LifecycleEvent::SessionRestored { .. } => restored = true,
                        LifecycleEvent::SessionDeleted { session_id } => deleted = Some(session_id),
                        LifecycleEvent::OperationFailed { operation, message, .. } => errors.push(format!("{operation}: {message}")),
                        LifecycleEvent::RestoreRetryFreshRecommended { .. } => errors.push("The saved agent conversation was not found. Use Restart fresh to begin a new one.".into()),
                        _ => {}
                    }
                }
                if let Some(id) = deleted.as_ref() {
                    if self.selected.as_ref() == Some(id) { self.selected = None; self.terminal = None; self.diff = None; self.diff_rx = None; }
                    self.confirmation = None;
                }
                let success = match action {
                    Some(Action::Create) if created.is_some() && did_start => Some("Session saved and tmux session started."),
                    Some(Action::Create) if created.is_some() => Some("Session saved, but agent launch failed."),
                    Some(Action::Restart) if did_start || restored => Some("Session restarted."),
                    Some(Action::Reattach) if restored => Some("Session reattached."),
                    Some(Action::Delete) if deleted.is_some() => Some("Session deleted."),
                    _ => None,
                };
                if !errors.is_empty() {
                    let mut messages = Vec::new();
                    if let Some(success) = success { messages.push(success.to_owned()); }
                    messages.extend(errors);
                    self.message = Some(messages.join(" "));
                } else if let Some(success) = success { self.message = Some(success.into()); }
                if let Some(id) = created { self.creating = false; self.select(id); }
                if self.selected.as_ref().is_some_and(|id| !self.live.contains(id)) { self.terminal = None; }
                self.attach_terminal();
            }
        }
    }
}
fn poll(s: &mut AppState, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    loop {
        match s.service.updates.try_recv() {
            Ok(update) => { s.apply_update(update); changed = true; }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                if s.ready || s.busy {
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
            s.terminal_error = Some(terminal.error().unwrap_or("Terminal disconnected").to_owned());
            changed = true;
        }
        tx.wake_after(Duration::from_millis(33));
    }
    if let Some(rx) = &s.diff_rx {
        match rx.try_recv() {
            Ok((id, result)) => { if s.selected.as_deref() == Some(&id) { s.diff = Some(result); } s.diff_rx = None; changed = true; }
            Err(mpsc::TryRecvError::Disconnected) => { s.diff = Some(Err("Git worker stopped unexpectedly".into())); s.diff_rx = None; changed = true; }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    tx.wake_after(Duration::from_millis(100));
    changed
}
fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('n') {
        s.creating = true;
        tx.focus("directory", true);
        true
    } else if ev.is_command('w') {
        s.selected = None;
        s.terminal = None;
        s.diff_rx = None;
        s.diff = None;
        true
    } else if ev.is_command('/') {
        tx.focus("search", true);
        true
    } else if matches!(ev.key, Key::Escape) {
        s.search.clear();
        true
    } else {
        false
    }
}
fn field(edit: &TextEdit, key: &'static str, placeholder: &'static str) -> El {
    let t = tok::theme(true);
    text_input(edit, tok::type_::BODY)
        .key(key)
        .label(placeholder)
        .single_line()
        .w_full()
        .padding(8.0)
        .fill(t.card)
        .color(t.text)
        .placeholder(placeholder, t.text_secondary)
}
fn status_label(session: &CoreSessionRecord) -> &'static str {
    match session.status {
        Some(SessionStatus::Working) => "Working",
        Some(SessionStatus::WaitingForInput) => "Waiting for input",
        Some(SessionStatus::ReadyForReview) => "Ready for review",
        Some(SessionStatus::Crashed) => "Crashed",
        None => "Unknown",
    }
}
fn view(s: &AppState, _: &mut Cx<AppState>) -> El {
    let t = tok::theme(true);
    let mut root =
        col()
            .w_full()
            .h_full()
            .padding(16.0)
            .gap(12.0)
            .fill(t.bg)
            .on_paste(|s: &mut AppState, text: &str, tx| {
                if tx.focused() == Some("session-terminal") {
                    if let Some((_, terminal)) = &s.terminal {
                        terminal.paste(text);
                    }
                }
            })
            .child(
                row()
                    .gap(16.0)
                    .child(text("Flotilla Sessions").color(t.text))
                    .child(text("+ New session").key("new-session").color(t.text).on_press_tx(
                        |s: &mut AppState, tx| {
                            s.creating = true;
                            tx.focus("directory", true);
                        },
                    )),
            );
    if let Some(message) = &s.message {
        root = root.child(text(message).color(t.text));
    }
    if s.creating {
        root = root.child(
            col()
                .gap(8.0)
                .child(
                    field(&s.directory, "directory", "Working directory")
                        .on_edit(|s: &mut AppState| &mut s.directory),
                )
                .child(field(&s.goal, "goal", "Goal").on_edit(|s: &mut AppState| &mut s.goal))
                .child(
                    row()
                        .gap(16.0)
                        .child(
                            text("Create and launch Codex")
                                .key("create-session")
                                .color(t.text)
                                .on_press(|s: &mut AppState| s.create()),
                        )
                        .child(
                            text("Cancel")
                                .color(t.text_secondary)
                                .on_press(|s: &mut AppState| s.creating = false),
                        ),
                ),
        );
    }
    let search = field(&s.search, "search", "Search sessions")
        .on_edit(|s: &mut AppState| &mut s.search)
        .on_input_key(|s: &mut AppState, event: &KeyEvent, _: &mut Tx| {
            if matches!(event.key, Key::Escape) {
                s.search.clear();
                true
            } else {
                false
            }
        });
    let mut list = col()
        .w(290.0)
        .h_full()
        .gap(6.0)
        .scroll(rune::ScrollSpec::default())
        .child(search);
    let query = s.search.text.to_lowercase();
    for session in &s.sessions {
        if !format!(
            "{} {} {} {} {}",
            session.title,
            session.goal,
            session.id,
            session.working_directory,
            session
                .worktree
                .as_ref()
                .map(|w| w.branch_name.as_str())
                .unwrap_or("")
        )
        .to_lowercase()
        .contains(&query)
        {
            continue;
        }
        let id = session.id.clone();
        let key = format!("session-row-{id}");
        list = list.child(
            col()
                .key(key)
                .w_full()
                .padding(10.0)
                .gap(4.0)
                .fill(t.card)
                .child(text(&session.title).color(t.text))
                .child(text(status_label(session)).color(t.text_secondary))
                .on_press(move |s: &mut AppState| s.select(id.clone())),
        );
    }
    let mut detail = col()
        .grow(1.0)
        .h_full()
        .padding(12.0)
        .gap(8.0)
        .scroll(rune::ScrollSpec::default());
    if let Some(session) = s
        .sessions
        .iter()
        .find(|v| Some(&v.id) == s.selected.as_ref())
    {
        let id = session.id.clone();
        let reattach_id = id.clone();
        let restart_id = id.clone();
        let fresh_id = id.clone();
        let delete_id = id.clone();
        detail = detail.child(
            row().gap(16.0)
                .child(text("Reattach").key("reattach-session").color(t.text).on_press(move |s: &mut AppState| s.request(Request::Reattach { id: reattach_id.clone() })))
                .child(text("Restart").key("restart-session").color(t.text).on_press(move |s: &mut AppState| s.request(Request::Restart { id: restart_id.clone(), fresh: false })))
                .child(text("Restart fresh").key("restart-fresh-session").color(t.text).on_press(move |s: &mut AppState| { if !s.busy { s.confirmation = Some(Confirmation::RestartFresh(fresh_id.clone())); } }))
                .child(text("Delete").key("delete-session").color(t.text).on_press(move |s: &mut AppState| { if !s.busy { s.confirmation = Some(Confirmation::Delete(delete_id.clone())); } })),
        );
        detail = detail
            .child(text(&session.title).color(t.text))
            .child(text(&format!("ID: {}", session.id)).color(t.text_secondary))
            .child(
                text(&format!("Directory: {}", session.working_directory)).color(t.text_secondary),
            )
            .child(
                text(&format!(
                    "Agent: {:?}  Model: {}  Effort: {:?}",
                    session.agent,
                    session.model.as_deref().unwrap_or("default"),
                    session.effort
                ))
                .color(t.text_secondary),
            )
            .child(
                text(&format!(
                    "Branch: {}",
                    session
                        .worktree
                        .as_ref()
                        .map(|worktree| worktree.branch_name.as_str())
                        .unwrap_or("current checkout")
                ))
                .color(t.text_secondary),
            )
            .child(
                text(&format!(
                    "Status: {}  Reason: {:?}",
                    status_label(session),
                    session.waiting_reason
                ))
                .color(t.text_secondary),
            )
            .child(
                text(&format!(
                    "Created: {} ms  Last active: {} ms",
                    session.created_at_unix_ms, session.last_active_at_unix_ms
                ))
                .color(t.text_secondary),
            )
            .child(text(&format!("Goal: {}", session.goal)).color(t.text));
        if let Some((id, terminal)) = &s.terminal {
            if id == &session.id {
                detail = detail.child(text("Terminal").color(t.text)).child(
                    col().w_full().h(300.0).min_h(300.0).child(terminal.element::<AppState>()),
                );
            }
        } else if session.terminal_scrollback.is_empty() {
            detail = detail.child(text("Scrollback").color(t.text));
            detail = detail.child(text("No scrollback available").color(t.text_secondary));
        } else {
            detail = detail.child(text("Scrollback").color(t.text));
            detail = detail.child(
                col()
                    .w_full()
                    .h(140.0)
                    .min_h(140.0)
                    .scroll(rune::ScrollSpec::default())
                    .child(
                        text(String::from_utf8_lossy(&session.terminal_scrollback).into_owned())
                            .color(t.text_secondary),
                    ),
            );
        }
        if let Some(error) = &s.terminal_error { detail = detail.child(text(error).color(tok::accent(3, true))); }
        detail = detail.child(text("Changes").color(t.text));
        match &s.diff {
            None => detail = detail.child(text("Loading changes…").color(t.text_secondary)),
            Some(Err(error)) => {
                detail =
                    detail.child(text(&format!("Git error: {error}")).color(tok::accent(3, true)))
            }
            Some(Ok(changes)) => {
                for file in changes
                    .staged
                    .iter()
                    .chain(&changes.unstaged)
                    .chain(&changes.untracked)
                {
                    detail = detail.child(diff_file(file));
                }
                if changes.staged.is_empty()
                    && changes.unstaged.is_empty()
                    && changes.untracked.is_empty()
                {
                    detail = detail.child(text("No changes").color(t.text_secondary));
                }
            }
        }
    } else {
        detail = detail.child(text("Select a session").color(t.text_secondary));
    }
    if let Some(confirmation) = &s.confirmation {
        match confirmation {
            Confirmation::RestartFresh(id) => {
                let id = id.clone();
                root = root.child(col().key("restart-fresh-confirmation").gap(8.0).padding(12.0).fill(t.card)
                    .child(text("Start a fresh conversation? The running agent will stop.").color(t.text))
                    .child(row().gap(16.0)
                        .child(text("Restart fresh").key("confirm-restart-fresh-session").color(t.text).on_press(move |s: &mut AppState| { s.confirmation = None; s.request(Request::Restart { id: id.clone(), fresh: true }); }))
                        .child(text("Cancel").key("cancel-restart-fresh-session").color(t.text_secondary).on_press(|s: &mut AppState| s.confirmation = None))));
            }
            Confirmation::Delete(id) => {
                let delete_id = id.clone();
                let remove_id = id.clone();
                let has_worktree = s.sessions.iter().find(|session| &session.id == id).is_some_and(|session| session.worktree.is_some());
                let mut actions = row().gap(16.0)
                    .child(text("Delete session; keep files").key("confirm-delete-session").color(t.text).on_press(move |s: &mut AppState| { s.confirmation = None; s.request(Request::Delete { id: delete_id.clone(), remove_worktree: false }); }))
                    .child(text("Cancel").key("cancel-delete-session").color(t.text_secondary).on_press(|s: &mut AppState| s.confirmation = None));
                if has_worktree {
                    actions = actions.child(text("Delete session and worktree").key("confirm-delete-worktree").color(tok::accent(3, true)).on_press(move |s: &mut AppState| { s.confirmation = None; s.request(Request::Delete { id: remove_id.clone(), remove_worktree: true }); }));
                }
                root = root.child(col().key("delete-confirmation").gap(8.0).padding(12.0).fill(t.card)
                    .child(text("Delete this session? Its agent will stop.").color(t.text)).child(actions));
            }
        }
    }
    root.child(row().w_full().grow(1.0).gap(12.0).child(list).child(detail))
}
fn diff_file(file: &FileDiff) -> El {
    let t = tok::theme(true);
    let mut body = col()
        .gap(2.0)
        .child(text(&format!("{} · {:?}", file.path, file.stage)).color(t.text));
    for hunk in &file.hunks {
        body = body.child(text(&hunk.header).color(t.text_secondary));
        for (old, new) in side_by_side(&hunk.lines) {
            let old_color = if old.starts_with('-') {
                tok::accent(3, true)
            } else {
                t.text_secondary
            };
            let new_color = if new.starts_with('+') {
                tok::accent(1, true)
            } else {
                t.text_secondary
            };
            body = body.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(text(old).w_full().grow(1.0).color(old_color))
                    .child(text(new).w_full().grow(1.0).color(new_color)),
            );
        }
    }
    body
}
fn side_by_side(lines: &[String]) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].starts_with('-') || lines[i].starts_with('+') {
            let mut removed = Vec::new();
            let mut added = Vec::new();
            while i < lines.len() && (lines[i].starts_with('-') || lines[i].starts_with('+')) {
                if lines[i].starts_with('-') {
                    removed.push(lines[i].clone());
                } else {
                    added.push(lines[i].clone());
                }
                i += 1;
            }
            for n in 0..removed.len().max(added.len()) {
                result.push((
                    removed.get(n).cloned().unwrap_or_default(),
                    added.get(n).cloned().unwrap_or_default(),
                ));
            }
        } else {
            result.push((lines[i].clone(), lines[i].clone()));
            i += 1;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use flotilla_core::{domain::AgentKind, session::lifecycle::SessionRuntimeConfig};

    fn test_state() -> (AppState, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rune-main-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = SessionRuntimeConfig::memory_default(&dir);
        cfg.db_path = dir.join("sessions.sqlite").to_string_lossy().into_owned();
        (AppState::with_service(SessionService::start_with_config(cfg)), dir)
    }

    #[test]
    fn aligns_changes_without_losing_unpaired_lines() {
        let lines = [" context", "-old", "-extra", "+new", " tail"].map(str::to_owned);
        assert_eq!(
            side_by_side(&lines),
            vec![
                (" context".into(), " context".into()),
                ("-old".into(), "+new".into()),
                ("-extra".into(), "".into()),
                (" tail".into(), " tail".into())
            ]
        );
    }

    fn test_record(id: &str, title: &str, dir: &std::path::Path, status: Option<SessionStatus>) -> CoreSessionRecord {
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
        state.apply_update(Update::Ready { sessions: vec![s1.clone(), s2.clone()], live: HashSet::new() });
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
        assert_eq!(state.sessions.iter().find(|s| s.id == "s1").unwrap().status, Some(SessionStatus::WaitingForInput));

        // Failed delete surfaces error and preserves selected session.
        state.apply_update(Update::Batch {
            action: Some(Action::Delete),
            events: vec![LifecycleEvent::OperationFailed { operation: "delete_session".into(), session_id: Some("s1".into()), message: "database is locked".into() }],
            sessions: vec![s1, s2],
            live: HashSet::new(),
        });
        assert_eq!(state.selected.as_deref(), Some("s1"));
        assert!(state.message.as_deref().unwrap_or("").contains("database is locked"));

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
            if let Some((_, terminal)) = &s.terminal {
                terminal.commit_ime(text);
            }
            true
        }
        Ime::Preedit(..) | Ime::Enabled | Ime::Disabled => true,
        _ => false,
    }
}

fn main() {
    rune::App::new(AppSpec::<AppState> {
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(
            "Flotilla Rune MVP",
            (1000.0, 700.0),
            AppState::default,
            view,
        )
    })
    .on_ime(on_ime)
    .run();
}
