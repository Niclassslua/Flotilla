#![forbid(unsafe_code)]
mod api;
use flotilla_core::{
    domain::{AgentKind, SessionMode, SessionStatus},
    git::{FileDiff, Git, GitChangesSnapshot},
    runtime::tmux::{tmux_capture_pane, tmux_dead_pane_exit, tmux_session_name},
    session::lifecycle::{CreateSessionInput, LifecycleEvent, SessionEngine},
    store::CoreSessionRecord,
};
use rune::{col, row, text, text_input, tok, AppSpec, Cx, El, Key, KeyEvent, TextEdit, Tx};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
struct AppState {
    engine: Option<SessionEngine>,
    sessions: Vec<CoreSessionRecord>,
    selected: Option<String>,
    directory: TextEdit,
    goal: TextEdit,
    search: TextEdit,
    creating: bool,
    message: Option<String>,
    diff: Option<Result<GitChangesSnapshot, String>>,
    diff_rx: Option<Receiver<(String, Result<GitChangesSnapshot, String>)>>,
    launch_checks: Vec<(String, Instant)>,
}
impl Default for AppState {
    fn default() -> Self {
        let (engine, message) = match api::open_engine() {
            Ok(e) => (Some(e), None),
            Err(e) => (None, Some(e)),
        };
        let sessions = engine
            .as_ref()
            .map(SessionEngine::all_sessions)
            .unwrap_or_default();
        Self {
            engine,
            sessions,
            selected: None,
            directory: TextEdit::new(""),
            goal: TextEdit::new(""),
            search: TextEdit::new(""),
            creating: false,
            message,
            diff: None,
            diff_rx: None,
            launch_checks: Vec::new(),
        }
    }
}
impl AppState {
    fn refresh(&mut self) {
        if let Some(engine) = &self.engine {
            self.sessions = engine.all_sessions();
        }
    }
    fn create(&mut self) {
        let directory = self.directory.text.trim().to_owned();
        let goal = self.goal.text.trim().to_owned();
        if !std::path::Path::new(&directory).is_dir() || goal.is_empty() {
            self.message = Some("Enter an existing directory and a goal.".into());
            return;
        }
        let Some(engine) = &mut self.engine else {
            return;
        };
        let mut events = engine.create_session(CreateSessionInput {
            id: None,
            title: goal.clone(),
            goal,
            agent: AgentKind::CodexCli,
            model: None,
            effort: None,
            project_id: None,
            working_directory: directory,
            use_new_worktree: false,
            branch_name: None,
            starting_mode: SessionMode::Act,
            auto_start: false,
        });
        if let Some(id) = events.iter().find_map(|event| match event {
            LifecycleEvent::SessionCreated { session } => Some(session.id.clone()),
            _ => None,
        }) {
            let path = std::env::var("PATH").unwrap_or_default();
            let home = std::env::var("HOME").unwrap_or_default();
            if flotilla_core::runtime::path::locate_executable_in("codex", &path, &home, &[])
                .is_some()
            {
                events.extend(engine.start_session(&id, 120, 40, false));
            } else {
                events.push(LifecycleEvent::OperationFailed {
                    operation: "start_session".into(),
                    session_id: Some(id),
                    message: "Codex executable not found".into(),
                });
            }
        }
        let (mut created, mut started, mut error) = (None, false, None);
        for event in events {
            match event {
                LifecycleEvent::SessionCreated { session } => created = Some(session.id),
                LifecycleEvent::SessionStarted {
                    tmux_session: Some(_),
                    ..
                } => started = true,
                LifecycleEvent::OperationFailed {
                    operation, message, ..
                } => error = Some(format!("{operation}: {message}")),
                _ => {}
            }
        }
        if !started {
            if let Some(id) = &created {
                engine.transition_direct(id, SessionStatus::Crashed);
            }
        }
        self.refresh();
        self.message = Some(match (created.as_ref(), started, error) {
            (Some(_), true, Some(error)) => format!("Session saved and tmux started, but {error}"),
            (Some(_), true, None) => "Session saved and tmux session started.".into(),
            (Some(_), false, error) => format!(
                "Session saved, but launch failed: {}",
                error.unwrap_or_else(|| "No tmux session started".into())
            ),
            (None, _, error) => format!(
                "Session could not be saved: {}",
                error.unwrap_or_else(|| "Unknown error".into())
            ),
        });
        if let Some(id) = created {
            self.creating = false;
            if started {
                self.launch_checks
                    .push((id.clone(), Instant::now() + Duration::from_secs(2)));
            }
            self.select(id);
        }
    }
    fn select(&mut self, id: String) {
        self.selected = Some(id.clone());
        self.diff = None;
        if let Some(engine) = &mut self.engine {
            engine.capture_scrollback(&id);
        }
        self.refresh();
        if let Some(session) = self.sessions.iter().find(|s| s.id == id) {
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
}
fn poll(s: &mut AppState, _: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(engine) = &mut s.engine {
        if let (Some(config), Some(executable)) =
            (&engine.config.tmux, &engine.config.tmux_executable)
        {
            let mut exited = Vec::new();
            s.launch_checks.retain(|(id, until)| {
                let name = tmux_session_name(id.clone());
                if let Some(exit) =
                    tmux_dead_pane_exit(executable.clone(), config.clone(), name.clone())
                {
                    let output = tmux_capture_pane(executable.clone(), config.clone(), name)
                        .unwrap_or_default();
                    let output: String = output.trim().chars().take(500).collect();
                    exited.push((
                        id.clone(),
                        format!("Agent exited during startup ({exit:?}). {output}"),
                    ));
                    false
                } else {
                    Instant::now() < *until
                }
            });
            for (id, message) in exited {
                engine.capture_scrollback(&id);
                engine.transition_direct(&id, SessionStatus::Crashed);
                s.message = Some(message);
                changed = true;
            }
        }
    }
    if changed {
        s.refresh();
    }
    if !s.launch_checks.is_empty() {
        tx.wake_after(Duration::from_millis(250));
    }
    if let Some(rx) = &s.diff_rx {
        match rx.try_recv() {
            Ok((id, result)) => {
                if s.selected.as_deref() == Some(&id) {
                    s.diff = Some(result);
                }
                s.diff_rx = None;
                return true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.diff = Some(Err("Git worker stopped unexpectedly".into()));
                s.diff_rx = None;
                return true;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        tx.wake_after(Duration::from_millis(100));
    }
    changed
}
fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.is_command('n') {
        s.creating = true;
        tx.focus("directory", true);
        true
    } else if ev.is_command('w') {
        s.selected = None;
        s.diff_rx = None;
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
            .child(
                row()
                    .gap(16.0)
                    .child(text("Flotilla Sessions").color(t.text))
                    .child(text("+ New session").color(t.text).on_press_tx(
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
        list = list.child(
            col()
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
            .child(text(&format!("Goal: {}", session.goal)).color(t.text))
            .child(text("Scrollback").color(t.text));
        if session.terminal_scrollback.is_empty() {
            detail = detail.child(text("No scrollback available").color(t.text_secondary));
        } else {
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
    use super::side_by_side;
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
}
fn main() {
    rune::run(AppSpec::<AppState> {
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(
            "Flotilla Rune MVP",
            (1000.0, 700.0),
            AppState::default,
            view,
        )
    });
}
