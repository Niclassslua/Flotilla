use super::*;
use flotilla_core::git::{DiffStage, FileDiff, FileDiffHunk, Git, GitFileChangeKind};
use rune::{Cursor, Phase, Tx};
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

const WIDTH: f32 = 360.0;
const MIN_WIDTH: f32 = 280.0;
const MAX_WIDTH: f32 = 480.0;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Target {
    id: String,
    path: String,
}

struct File {
    kind: GitFileChangeKind,
    stage: Stage,
    diffs: Vec<FileDiff>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Unstaged,
    Untracked,
    Partial,
    Staged,
}

impl Stage {
    fn has_index_changes(self) -> bool {
        matches!(self, Self::Staged | Self::Partial)
    }
}

struct Snapshot {
    comparison: bool,
    branch: Option<String>,
    base: String,
    files: Result<BTreeMap<String, File>, String>,
}

struct Mutation {
    target: Target,
    commit: bool,
    rx: Receiver<Result<(), String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Changes,
    Branches,
    Log,
    Checks,
}

pub(crate) struct Changes {
    target: Option<Target>,
    width: f32,
    comparison: bool,
    snapshot: Option<Snapshot>,
    read: Option<Receiver<(Target, Snapshot)>>,
    mutations: Vec<Mutation>,
    action_error: Option<String>,
    refreshing_index: bool,
    expanded: Option<String>,
    message: TextEdit,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            target: None,
            width: WIDTH,
            comparison: false,
            snapshot: None,
            read: None,
            mutations: Vec::new(),
            action_error: None,
            refreshing_index: false,
            expanded: None,
            message: TextEdit::new(""),
        }
    }
}

impl Changes {
    fn retarget(&mut self, target: Option<Target>) -> bool {
        if self.target == target {
            return false;
        }
        self.target = target;
        self.comparison = false;
        self.snapshot = None;
        self.read = None;
        self.action_error = None;
        self.refreshing_index = false;
        self.expanded = None;
        self.message = TextEdit::new("");
        true
    }

    fn is_mutating(&self, path: &str) -> bool {
        self.mutations
            .iter()
            .any(|mutation| mutation.target.path == path)
    }

    fn files(&self) -> Option<&BTreeMap<String, File>> {
        self.snapshot
            .as_ref()
            .filter(|snapshot| snapshot.comparison == self.comparison)?
            .files
            .as_ref()
            .ok()
    }

    fn selected_count(&self) -> usize {
        self.files().map_or(0, |files| {
            files
                .values()
                .filter(|file| file.stage.has_index_changes())
                .count()
        })
    }
}

fn target(s: &AppState) -> Option<Target> {
    let id = s.selected.as_ref()?;
    let session = s.sessions.iter().find(|session| &session.id == id)?;
    Some(Target {
        id: id.clone(),
        path: session.working_directory.clone(),
    })
}

pub(crate) fn available(s: &AppState) -> bool {
    target(s).is_some()
}

pub(crate) fn toggle(s: &mut AppState, tx: &mut Tx) {
    if s.inspector_open {
        close(s, tx);
    } else if available(s) {
        s.inspector_open = true;
        s.refresh_diff();
        restore_focus(s, tx);
    }
}

fn close(s: &mut AppState, tx: &mut Tx) {
    s.inspector_open = false;
    restore_focus(s, tx);
}

fn restore_focus(s: &AppState, tx: &mut Tx) {
    let live = s
        .selected_terminal()
        .is_some_and(|terminal| !terminal.disconnected());
    tx.focus(
        if live {
            "session-terminal"
        } else {
            "toggle-diff"
        },
        true,
    );
}

pub(crate) fn refresh(s: &mut AppState) {
    s.changes.retarget(target(s));
    let changes = &mut s.changes;
    let Some(target) = &changes.target else {
        return;
    };
    if s.fixture || !s.inspector_open || changes.read.is_some() || changes.is_mutating(&target.path)
    {
        return;
    }
    let target = target.clone();
    let comparison = changes.comparison;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let snapshot = read_snapshot(target.path.clone(), comparison);
        let _ = tx.send((target, snapshot));
    });
    changes.read = Some(rx);
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    // Drop the read receiver before polling it when either part of its target changes.
    let mut changed = s.changes.retarget(target(s));
    let mut refresh_needed = changed;
    let changes = &mut s.changes;
    if let Some(rx) = &changes.read {
        match rx.try_recv() {
            Ok((target, snapshot)) => {
                changes.read = None;
                if changes.target.as_ref() == Some(&target)
                    && changes.comparison == snapshot.comparison
                {
                    changes.refreshing_index = false;
                    if snapshot.files.is_ok()
                        || changes.action_error.is_none()
                        || changes.files().is_none()
                    {
                        changes.snapshot = Some(snapshot);
                    }
                    changed = true;
                }
            }
            Err(TryRecvError::Disconnected) => {
                changes.read = None;
                if changes.refreshing_index
                    || changes
                        .snapshot
                        .as_ref()
                        .is_none_or(|snapshot| snapshot.comparison != changes.comparison)
                {
                    changes.refreshing_index = false;
                    changes.snapshot = Some(Snapshot {
                        comparison: changes.comparison,
                        branch: None,
                        base: "main".into(),
                        files: Err("Git worker stopped unexpectedly".into()),
                    });
                }
                changed = true;
            }
            Err(TryRecvError::Empty) => (),
        }
    }
    changes.mutations.retain(|mutation| {
        let result = match mutation.rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => Err("Git worker stopped unexpectedly".into()),
        };
        if let Some(target) = &changes.target {
            if target.path == mutation.target.path {
                refresh_needed = true;
                changes.refreshing_index |= result.is_ok();
            }
            if target == &mutation.target {
                changes.action_error = result.err();
                if mutation.commit && changes.action_error.is_none() {
                    changes.message = TextEdit::new("");
                }
                changed = true;
            }
        }
        false
    });
    if refresh_needed {
        // Keep the last list as context, but wait for an index refresh before another action.
        refresh(s);
        changed = true;
    }
    changed
}

fn read_snapshot(path: String, comparison: bool) -> Snapshot {
    let git = Git::new(None, HashMap::new());
    let branch = git.current_branch(path.clone()).ok().or_else(|| {
        git.list_worktrees(path.clone())
            .ok()?
            .into_iter()
            .find(|worktree| worktree.path == path)
            .map(|worktree| worktree.branch)
    });
    let base = git
        .default_branch(path.clone())
        .unwrap_or_else(|_| branch.clone().unwrap_or_else(|| "main".into()));
    let files = if comparison {
        git.changes_compared(base.clone(), path).map(|files| {
            files
                .into_iter()
                .map(|file| {
                    let diff = FileDiff {
                        path: file.path.clone(),
                        hunks: file.hunks,
                        stage: DiffStage::Unstaged,
                    };
                    (
                        file.path,
                        File {
                            kind: file.kind,
                            stage: Stage::Unstaged,
                            diffs: vec![diff],
                        },
                    )
                })
                .collect()
        })
    } else {
        git.changes(path).map(|snapshot| {
            use GitFileChangeKind::*;
            let mut files: BTreeMap<_, _> = snapshot
                .status
                .into_iter()
                .map(|entry| {
                    let untracked = entry.is_untracked();
                    let indexed = !untracked && entry.index_status != " ";
                    let stage = match (untracked, indexed, entry.worktree_status.as_str()) {
                        (true, _, _) => Stage::Untracked,
                        (_, true, " ") => Stage::Staged,
                        (_, true, _) => Stage::Partial,
                        _ => Stage::Unstaged,
                    };
                    let markers = [entry.index_status.as_str(), entry.worktree_status.as_str()];
                    let kind = if untracked || markers.contains(&"A") {
                        Added
                    } else if markers.contains(&"D") {
                        Deleted
                    } else if markers.iter().any(|marker| matches!(*marker, "R" | "C")) {
                        Renamed
                    } else {
                        Modified
                    };
                    (
                        entry.path,
                        File {
                            kind,
                            stage,
                            diffs: Vec::new(),
                        },
                    )
                })
                .collect();
            for diff in snapshot
                .staged
                .into_iter()
                .chain(snapshot.unstaged)
                .chain(snapshot.untracked)
            {
                if let Some(file) = files.get_mut(&diff.path) {
                    file.diffs.push(diff);
                }
            }
            files
        })
    }
    .map_err(|error| error.to_string());
    Snapshot {
        comparison,
        branch,
        base,
        files,
    }
}

enum Action {
    Stage(String),
    Unstage(String),
    Discard { path: String, untracked: bool },
    Commit(String),
}

fn mutate(s: &mut AppState, source: &Target, action: Action) {
    if !s.inspector_open || s.fixture || target(s).as_ref() != Some(source) {
        return;
    }
    let changes = &mut s.changes;
    if changes.comparison
        || changes.target.as_ref() != Some(source)
        || changes.refreshing_index
        || changes.is_mutating(&source.path)
    {
        return;
    }
    let commit = matches!(action, Action::Commit(_));
    let commit_env = if commit { s.commit_environment(Some(&source.id)) } else { HashMap::new() };
    let changes = &mut s.changes;
    let path = source.path.clone();
    let (tx, rx) = mpsc::channel();
    changes.read = None;
    thread::spawn(move || {
        let git = Git::new(
            None,
            HashMap::from([("GIT_LITERAL_PATHSPECS".into(), "1".into())]),
        );
        let result = match action {
            Action::Stage(file) => git.stage(vec![file], path),
            Action::Unstage(file) => git.unstage(vec![file], path),
            Action::Discard { path: file, untracked } => git.discard_file(file, path, untracked),
            Action::Commit(message) => git.commit(message, path, commit_env),
        };
        let _ = tx.send(result.map_err(|error| error.to_string()));
    });
    changes.mutations.push(Mutation {
        target: source.clone(),
        commit,
        rx,
    });
}

pub(super) fn discard(s: &mut AppState, source: &Target, path: &str, untracked: bool) {
    let Some(file) = s.changes.files().and_then(|files| files.get(path)) else { return };
    if file.stage != Stage::Staged && (file.stage == Stage::Untracked) == untracked {
        mutate(s, source, Action::Discard { path: path.to_owned(), untracked });
    }
}

fn commit(s: &mut AppState, source: &Target) {
    let message = s.changes.message.text.trim();
    if s.changes.selected_count() > 0 && !message.is_empty() {
        mutate(s, source, Action::Commit(message.to_owned()));
    }
}

fn set_mode(s: &mut AppState, comparison: bool) {
    let changes = &mut s.changes;
    if changes.comparison != comparison {
        changes.comparison = comparison;
        changes.read = None;
        changes.expanded = None;
        s.refresh_diff();
    }
}

pub(super) fn view(s: &AppState) -> El {
    let changes = &s.changes;
    let source = target(s);
    let current = source.is_some() && source == changes.target;
    let snapshot = changes.snapshot.as_ref().filter(|_| current);
    let comparison = current && changes.comparison;
    let base = snapshot.map_or("main", |snapshot| snapshot.base.as_str());
    let pending = (current && changes.refreshing_index)
        || source
            .as_ref()
            .is_some_and(|source| changes.is_mutating(&source.path));
    let width = changes.width;
    let mut header = row()
        .w_full()
        .h(38.0)
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::MEDIUM)
        .child(icon(s, "git", 13.0))
        .child(text("Git").font(theme::LABEL));
    if let Some(branch) = snapshot
        .and_then(|snapshot| snapshot.branch.as_deref())
        .or_else(|| super::inspector_branches::current_branch(s))
    {
        header = header.child(
            caption(branch)
                .key("changes-branch")
                .font(theme::MONO_CAPTION)
                .min_w(0.0)
                .truncate_middle(),
        );
    }
    header = header.child(el().grow(1.0)).child(
        button_content("close-diff", "Close Git sidebar")
            .child(icon(s, theme::icon_map::XMARK, 11.0))
            .on_press_tx(close),
    );

    let mut tabs = row().key("git-tabs").w_full();
    for (tab, key, name, enabled) in [
        (Tab::Changes, "git-tab-changes", "Changes", true),
        (Tab::Branches, "git-tab-branches", "Branches", true),
        (Tab::Log, "git-tab-log", "Log", true),
        (Tab::Checks, "git-tab-checks", "Checks", true),
    ] {
        let active = s.inspector_tab == tab;
        let ink = if active {
            dark::accent::OCEAN
        } else {
            dark::stroke::SUBTLE
        };
        let mut tab_el = row()
            .key(key)
            .label(name)
            .role("tab")
            .grow(1.0)
            .w(0.0)
            .h(32.0)
            .center()
            .gap(4.0)
            .fill(if active {
                color(dark::surfaces::ELEVATED).alpha(0.65)
            } else {
                rune::Color::TRANSPARENT
            })
            .border_sides(
                [
                    0.0,
                    0.0,
                    if active { borders::MEDIUM } else { borders::THIN },
                    0.0,
                ],
                color(ink),
            )
            .child(
                caption(name)
                    .font(rune::TextStyle {
                        weight: if active { 600.0 } else { 500.0 },
                        ..theme::CAPTION
                    })
                    .color(color(if active {
                        dark::text::PRIMARY
                    } else if enabled {
                        dark::text::SECONDARY
                    } else {
                        dark::text::MUTED
                    })),
            );
        if tab == Tab::Checks {
            if let Some(id) = s.selected.as_deref() {
                if let Some(dot) = super::inspector_checks::tab_dot(s, id) {
                    tab_el = tab_el.child(dot);
                }
            }
        }
        if enabled {
            tab_el = tab_el
                .focusable(true)
                .hover_fill(color(dark::stroke::SUBTLE))
                .on_press(move |s: &mut AppState| {
                    s.inspector_tab = tab;
                    match tab {
                        Tab::Changes => refresh(s),
                        Tab::Branches => super::inspector_branches::refresh(s),
                        Tab::Log => super::inspector_log::refresh(s),
                        Tab::Checks => {}
                    }
                });
        } else {
            tab_el = tab_el.disabled(true);
        }
        tabs = tabs.child(tab_el);
    }
    let mut drawer = col()
        .key("changes-inspector")
        .w(width)
        .min_w(width)
        .h_full()
        .fill(color(dark::surfaces::SIDEBAR))
        .border_sides([0.0, 0.0, 0.0, borders::THIN], color(dark::stroke::MEDIUM))
        .child(header)
        .child(rule())
        .child(tabs);
    match s.inspector_tab {
        Tab::Branches => {
            drawer = drawer.child(super::inspector_branches::view(s));
        }
        Tab::Log => {
            drawer = drawer.child(super::inspector_log::view(s));
        }
        Tab::Checks => {
            drawer = drawer.child(super::inspector_checks::view(s));
        }
        Tab::Changes => {
            if let Some(error) = changes.action_error.as_deref().filter(|_| current) {
                drawer = drawer.child(
                    row()
                        .key("changes-action-error")
                        .w_full()
                        .center_y()
                        .gap(spacing::SMALL)
                        .padding(spacing::SMALL)
                        .fill(color(dark::surfaces::ELEVATED))
                        .child(
                            caption(error)
                                .color(color(dark::diff::REMOVED))
                                .min_w(0.0)
                                .grow(1.0)
                                .wrap_anywhere()
                                .max_lines(3)
                                .help(error),
                        )
                        .child(
                            button_content("dismiss-git-error", "Dismiss error")
                                .child(icon(s, theme::icon_map::XMARK, 11.0))
                                .on_press(|s: &mut AppState| s.changes.action_error = None),
                        ),
                );
            }

            let segment = |key, label: &str, compared| {
                button(key, label)
                    .center()
                    .grow(1.0)
                    .w(0.0)
                    .checked(comparison == compared)
                    .fill(color(if comparison == compared {
                        dark::stroke::MEDIUM
                    } else {
                        dark::surfaces::ELEVATED
                    }))
                    .on_press(move |s: &mut AppState| set_mode(s, compared))
            };
            drawer = drawer
                .child(
                    row().key("changes-mode").w_full().h(56.0).center().child(
                        row()
                            .w(198.0)
                            .fill(color(dark::surfaces::ELEVATED))
                            .radius(radii::SMALL)
                            .child(segment("changes-uncommitted", "Uncommitted", false))
                            .child(segment("changes-vs-main", &format!("Vs {base}"), true)),
                    ),
                )
                .child(rule());

            let list = col().key("changes-list").w_full().grow(1.0).min_h(0.0);
            drawer = drawer.child(
                match snapshot
                    .filter(|snapshot| snapshot.comparison == comparison)
                    .map(|snapshot| &snapshot.files)
                {
                    Some(Ok(files)) if !files.is_empty() => {
                        let source = source.as_ref().expect("a snapshot has an active target");
                        let mut list = list.scroll(rune::ScrollSpec::default());
                        for (path, file) in files {
                            list = list
                                .child(file_row(s, source, path, file, comparison, pending))
                                .child(rule());
                            if changes.expanded.as_deref() == Some(path) {
                                for diff in &file.diffs {
                                    list = list.child(diff_file(diff, None).padding(spacing::SMALL));
                                }
                            }
                        }
                        list
                    }
                    Some(Ok(_)) if comparison => list
                        .center()
                        .child(text("No Branch Changes"))
                        .child(caption(format!("This branch matches {base}."))),
                    Some(Ok(_)) => list
                        .center()
                        .child(text("Working Tree Clean"))
                        .child(caption("There are no uncommitted files.")),
                    Some(Err(error)) => list
                        .center()
                        .padding(spacing::MEDIUM)
                        .child(text("Couldn’t Read Changes"))
                        .child(caption(format!("Git error: {error}")).wrap_anywhere()),
                    None => list.center().child(caption("Reading changes…")),
                },
            );
            if !comparison {
                if let Some(source) = source {
                    drawer = drawer
                        .child(rule())
                        .child(composer(changes, source, current, pending));
                }
            }
        }
    }
    drawer.child(
        el().key("changes-divider")
            .w(7.0)
            .pin(Some(0.0), Some(0.0), None, Some(0.0))
            .cursor(Cursor::ResizeEw)
            .on_drag(|s: &mut AppState, drag, _| match drag.phase {
                Phase::Down => drag.data = s.changes.width,
                Phase::Move => s.changes.width = (drag.data - drag.dx).clamp(MIN_WIDTH, MAX_WIDTH),
                Phase::Up if drag.cancelled() => s.changes.width = drag.data,
                Phase::Up => (),
            }),
    )
}

fn rule() -> El {
    el().w_full()
        .h(borders::THIN)
        .fill(color(dark::stroke::SUBTLE))
}

fn file_row(
    s: &AppState,
    source: &Target,
    path: &str,
    file: &File,
    comparison: bool,
    pending: bool,
) -> El {
    use GitFileChangeKind::*;
    let (kind, ink) = match file.kind {
        Added => ("A", dark::diff::ADDED),
        Deleted => ("D", dark::diff::REMOVED),
        Renamed | Copied => ("R", dark::status::REVIEW),
        _ => ("M", dark::status::WAITING),
    };
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut line = row()
        .key(format!("changes-file-{path}"))
        .w_full()
        .h(38.0)
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::MEDIUM);
    if !comparison {
        let in_index = file.stage.has_index_changes();
        let (mark, label, tint) = match file.stage {
            Stage::Staged => ("✓", format!("Staged: Unstage {path}"), dark::accent::OCEAN),
            Stage::Partial => (
                "−",
                format!("Partially Staged: Unstage {path}"),
                dark::status::WAITING,
            ),
            Stage::Untracked => ("", format!("Untracked: Stage {path}"), dark::text::MUTED),
            Stage::Unstaged => ("", format!("Unstaged: Stage {path}"), dark::text::MUTED),
        };
        let stage = button_content(format!("changes-stage-{path}"), &label)
            .role("checkbox")
            .checked(in_index)
            .disabled(pending)
            .focusable(!pending)
            .w(18.0)
            .h(24.0)
            .padding(0.0)
            .center()
            .fill(color(dark::surfaces::SIDEBAR))
            .child(
                el().w(13.0)
                    .h(13.0)
                    .center()
                    .radius(2.0)
                    .border(1.0, color(tint))
                    .child(caption(mark).color(color(tint))),
            );
        let source = source.clone();
        let path = path.to_owned();
        line = line.child(
            if file.stage == Stage::Partial {
                stage.checked_mixed()
            } else {
                stage
            }
            .on_press(move |s: &mut AppState| {
                let action = if in_index {
                    Action::Unstage(path.clone())
                } else {
                    Action::Stage(path.clone())
                };
                mutate(s, &source, action);
            }),
        );
    }
    let stat = stats(file.diffs.iter().flat_map(|diff| &diff.hunks));
    line = line
        .child(
            el().w(18.0)
                .h(18.0)
                .center()
                .radius(4.0)
                .fill(color(dark::surfaces::ELEVATED))
                .child(caption(kind).font(theme::MONO_CAPTION).color(color(ink))),
        )
        .child(
            row()
                .min_w(0.0)
                .grow(1.0)
                .gap(spacing::X_SMALL)
                .center_y()
                .child(text(name).font(theme::CAPTION).min_w(0.0).truncate())
                .child(caption(directory).min_w(0.0).truncate_middle()),
        )
        .child(if stat.additions == 0 && stat.deletions == 0 {
            caption("—")
        } else {
            diff_badge(Some(&stat))
        });
    if !comparison && file.stage != Stage::Staged {
        let target = source.clone();
        let path = path.to_owned();
        let untracked = file.stage == Stage::Untracked;
        line = line.child(
            button_content(format!("changes-discard-{path}"), &format!("Discard changes in {path}"))
                .padding(3.0)
                .fill(color(dark::surfaces::SIDEBAR))
                .child(icon(s, "trash-2", 12.0))
                .disabled(pending)
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.open_confirmation(Confirmation::DiscardChange {
                        target: target.clone(), path: path.clone(), untracked,
                    }, tx);
                })
        );
    }
    if !file.diffs.is_empty() {
        let expanded = s.changes.expanded.as_deref() == Some(path);
        let path = path.to_owned();
        let diff_label = match file.stage {
            Stage::Partial => "Staged and Unstaged diff",
            _ => "diff",
        };
        let disclosure = button_content(
            format!("changes-inspect-{path}"),
            &format!(
                "{} {diff_label} for {path}",
                if expanded { "Hide" } else { "Show" }
            ),
        )
        .checked(expanded)
        .fill(color(dark::surfaces::SIDEBAR))
        .child(icon(
            s,
            if expanded {
                "chevron-down"
            } else {
                "chevron-right"
            },
            10.0,
        ))
        .on_press(move |s: &mut AppState| {
            s.changes.expanded = (!expanded).then(|| path.clone());
        });
        line = line.child(disclosure);
    }
    line
}

pub(super) fn stats<'a>(hunks: impl Iterator<Item = &'a FileDiffHunk>) -> GitDiffStat {
    let mut stat = GitDiffStat::default();
    for line in hunks.flat_map(|hunk| &hunk.lines) {
        stat.additions += i64::from(line.starts_with('+'));
        stat.deletions += i64::from(line.starts_with('-'));
    }
    stat
}

fn composer(changes: &Changes, source: Target, current: bool, pending: bool) -> El {
    let selected = if current { changes.selected_count() } else { 0 };
    let enabled = selected > 0 && !changes.message.text.trim().is_empty() && !pending;
    let submit_target = source.clone();
    col()
        .key("changes-composer")
        .w_full()
        .gap(spacing::SMALL)
        .padding(spacing::MEDIUM)
        .child(
            field(&changes.message, "changes-commit-message", "Commit message")
                .single_line()
                .disabled(pending)
                .on_edit(|s: &mut AppState| &mut s.changes.message)
                .on_submit(move |s: &mut AppState, _| commit(s, &submit_target)),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(caption(format!("{selected} selected")).key("changes-selected-count"))
                .child(
                    button("changes-commit", "Commit")
                        .disabled(!enabled)
                        .focusable(enabled)
                        .fill(color(if enabled {
                            dark::accent::OCEAN
                        } else {
                            dark::surfaces::ELEVATED
                        }))
                        .on_press(move |s: &mut AppState| commit(s, &source)),
                ),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiffSide {
    Old,
    New,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DiffRenderOptions {
    pub(crate) side_by_side: bool,
    pub(crate) wrap_lines: bool,
    pub(crate) clickable_lines: bool,
}

pub(super) fn diff_file(file: &FileDiff, heading: Option<&str>) -> El {
    diff_file_with_options(
        file,
        heading,
        DiffRenderOptions {
            side_by_side: true,
            wrap_lines: true,
            clickable_lines: false,
        },
    )
}

pub(super) fn diff_file_with_options(
    file: &FileDiff,
    heading: Option<&str>,
    options: DiffRenderOptions,
) -> El {
    let mut body = col().w_full().gap(spacing::X_SMALL);
    if let Some(heading) = heading {
        body = body.child(caption(heading).font(theme::LABEL));
    }
    let paint = |line: String, prefix, ink| {
        let style = if line.starts_with(prefix) {
            ink
        } else {
            dark::text::SECONDARY
        };
        let label = caption(line)
            .font(theme::MONO_CAPTION)
            .color(color(style));
        if options.wrap_lines {
            label.min_w(0.0).w(0.0).grow(1.0).wrap_anywhere()
        } else {
            label
        }
    };
    let mut hunks_col = col().w_full().gap(spacing::X_SMALL);
    if !options.wrap_lines {
        hunks_col = hunks_col.scroll_x();
    }
    for hunk in &file.hunks {
        hunks_col = hunks_col.child(caption(&hunk.header).font(theme::MONO_CAPTION).truncate());
        if options.side_by_side {
            for (idx, (old, new)) in side_by_side(&hunk.lines).into_iter().enumerate() {
                let line_num = idx + 1;
                let mut diff_row = row()
                    .w_full()
                    .gap(spacing::X_SMALL)
                    .child(paint(old, '-', dark::diff::REMOVED))
                    .child(paint(new, '+', dark::diff::ADDED));
                if options.clickable_lines {
                    let path = file.path.clone();
                    diff_row = diff_row
                        .key(format!("review-diff-line-{}-{line_num}", file.path))
                        .hover_fill(color(dark::surfaces::ELEVATED).alpha(0.6))
                        .on_press(move |s: &mut AppState| {
                            s.review.comment_draft =
                                Some((path.clone(), Some(DiffSide::New), Some(line_num), TextEdit::new("")));
                        });
                }
                hunks_col = hunks_col.child(diff_row);
            }
        } else {
            for (idx, line) in hunk.lines.iter().enumerate() {
                let line_num = idx + 1;
                let (side, prefix, ink) = if line.starts_with('-') {
                    (DiffSide::Old, '-', dark::diff::REMOVED)
                } else if line.starts_with('+') {
                    (DiffSide::New, '+', dark::diff::ADDED)
                } else {
                    (DiffSide::New, ' ', dark::text::SECONDARY)
                };
                let label = caption(line)
                    .font(theme::MONO_CAPTION)
                    .color(color(if prefix == ' ' { dark::text::SECONDARY } else { ink }));
                let label = if options.wrap_lines {
                    label.w_full().wrap_anywhere()
                } else {
                    label
                };
                let mut diff_row = row().w_full().child(label);
                if options.clickable_lines {
                    let path = file.path.clone();
                    diff_row = diff_row
                        .key(format!("review-diff-line-{}-{line_num}", file.path))
                        .hover_fill(color(dark::surfaces::ELEVATED).alpha(0.6))
                        .on_press(move |s: &mut AppState| {
                            s.review.comment_draft =
                                Some((path.clone(), Some(side), Some(line_num), TextEdit::new("")));
                        });
                }
                hunks_col = hunks_col.child(diff_row);
            }
        }
    }
    body.child(hunks_col)
}
pub(crate) fn side_by_side(lines: &[String]) -> Vec<(String, String)> {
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
