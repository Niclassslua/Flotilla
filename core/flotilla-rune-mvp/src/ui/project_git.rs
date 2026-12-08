use super::*;
use flotilla_core::git::{
    graph_rows, FileDiff, Git, GitCommit, GitCommitDetail, GitFileChangeKind, GitWorktree,
    GraphNode, GraphRow, GraphSegmentKind,
};
use rune::Phase;
use std::{
    collections::{BTreeMap, HashMap},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SubTab {
    #[default]
    Commits,
    Changes,
}

#[derive(Clone)]
pub(crate) struct ChangeEntry {
    pub(crate) kind: GitFileChangeKind,
    pub(crate) staged: bool,
    pub(crate) diffs: Vec<FileDiff>,
}

struct Snapshot {
    project_id: String,
    scope_path: String,
    worktrees: Vec<GitWorktree>,
    branch: Option<String>,
    commits: Result<Vec<GitCommit>, String>,
    changes: Result<BTreeMap<String, ChangeEntry>, String>,
}

struct DetailResult {
    project_id: String,
    scope_path: String,
    sha: String,
    detail: Result<GitCommitDetail, String>,
}

struct ActionResult {
    project_id: String,
    scope_path: String,
    message: Option<String>,
    clear_commit_message: bool,
    error: Option<String>,
}

pub(crate) struct ProjectGitState {
    pub(crate) scope_path: String,
    pub(crate) subtab: SubTab,
    pub(crate) worktrees: Vec<GitWorktree>,
    pub(crate) branch: Option<String>,
    pub(crate) commits: Option<Result<Vec<GitCommit>, String>>,
    pub(crate) graph: HashMap<String, GraphRow>,
    pub(crate) split_width: f32,
    pub(crate) changes: Option<Result<BTreeMap<String, ChangeEntry>, String>>,
    pub(crate) search: TextEdit,
    pub(crate) selected_sha: Option<String>,
    pub(crate) detail: Option<(String, Result<GitCommitDetail, String>)>,
    pub(crate) expanded_file: Option<String>,
    pub(crate) commit_message: TextEdit,
    pub(crate) error: Option<String>,
    pub(crate) status_note: Option<String>,
    scope_picker_open: bool,
    load_rx: Option<Receiver<Snapshot>>,
    detail_rx: Option<Receiver<DetailResult>>,
    action_rx: Option<Receiver<ActionResult>>,
}

impl ProjectGitState {
    fn new(root_path: &str) -> Self {
        Self {
            scope_path: root_path.to_owned(),
            subtab: SubTab::Commits,
            worktrees: Vec::new(),
            branch: None,
            commits: None,
            graph: HashMap::new(),
            split_width: 380.0,
            changes: None,
            search: TextEdit::new(""),
            selected_sha: None,
            detail: None,
            expanded_file: None,
            commit_message: TextEdit::new(""),
            error: None,
            status_note: None,
            scope_picker_open: false,
            load_rx: None,
            detail_rx: None,
            action_rx: None,
        }
    }
}

pub(crate) fn enter(
    s: &mut AppState,
    project_id: &str,
    root_path: &str,
    context: Option<&super::project_overview::GitContext>,
) {
    let state = s
        .project_git
        .entry(project_id.to_owned())
        .or_insert_with(|| ProjectGitState::new(root_path));
    if let Some(ctx) = context {
        state.subtab = if ctx.changes {
            SubTab::Changes
        } else {
            SubTab::Commits
        };
        if let Some(worktree) = &ctx.worktree {
            state.scope_path = worktree.clone();
        }
        if let Some(sha) = &ctx.commit {
            state.selected_sha = Some(sha.clone());
            state.detail = None;
        }
    }
    state.scope_picker_open = false;
    refresh(s, project_id);
}

pub(crate) fn refresh(s: &mut AppState, project_id: &str) {
    if s.fixture {
        return;
    }
    let Some(state) = s.project_git.get_mut(project_id) else {
        return;
    };
    let project_id = project_id.to_owned();
    let scope_path = state.scope_path.clone();
    let (tx, rx) = mpsc::channel();
    state.load_rx = Some(rx);
    let selected_sha = state.selected_sha.clone();
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let worktrees = git.list_worktrees(scope_path.clone()).unwrap_or_default();
        let branch = git.current_branch(scope_path.clone()).ok();
        let commits = git
            .log_graph(scope_path.clone(), 120)
            .map_err(|e| e.to_string());
        let changes = read_changes(&git, &scope_path);
        let _ = tx.send(Snapshot {
            project_id,
            scope_path,
            worktrees,
            branch,
            commits,
            changes,
        });
    });
    if let Some(sha) = selected_sha {
        load_detail(s, &state_id_workaround(s, &sha));
    }
}

fn state_id_workaround(_s: &AppState, sha: &str) -> String {
    sha.to_owned()
}

fn load_detail(s: &mut AppState, sha: &str) {
    let Some(project) = s.active_project() else {
        return;
    };
    let project_id = project.id.clone();
    let Some(state) = s.project_git.get_mut(&project_id) else {
        return;
    };
    state.selected_sha = Some(sha.to_owned());
    let scope_path = state.scope_path.clone();
    let sha = sha.to_owned();
    let (tx, rx) = mpsc::channel();
    state.detail_rx = Some(rx);
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let detail = git
            .commit_detail(sha.clone(), scope_path.clone())
            .map_err(|e| e.to_string());
        let _ = tx.send(DetailResult {
            project_id,
            scope_path,
            sha,
            detail,
        });
    });
}

fn read_changes(git: &Git, path: &str) -> Result<BTreeMap<String, ChangeEntry>, String> {
    let status = git.status(path.to_owned()).map_err(|e| e.to_string())?;
    let staged_diffs = git.diff(path.to_owned(), true).map_err(|e| e.to_string())?;
    let unstaged_diffs = git
        .diff(path.to_owned(), false)
        .map_err(|e| e.to_string())?;

    let mut files = BTreeMap::new();
    for entry in status {
        let untracked = entry.is_untracked();
        let staged = !untracked && entry.index_status != " ";
        let markers = [entry.index_status.as_str(), entry.worktree_status.as_str()];
        let kind = if untracked || markers.contains(&"A") {
            GitFileChangeKind::Added
        } else if markers.contains(&"D") {
            GitFileChangeKind::Deleted
        } else if markers.iter().any(|m| matches!(*m, "R" | "C")) {
            GitFileChangeKind::Renamed
        } else {
            GitFileChangeKind::Modified
        };
        files.insert(
            entry.path,
            ChangeEntry {
                kind,
                staged,
                diffs: Vec::new(),
            },
        );
    }
    for diff in staged_diffs.into_iter().chain(unstaged_diffs) {
        let key = diff.path.clone();
        if let Some(entry) = files.get_mut(&key) {
            entry.diffs.push(diff);
        }
    }
    Ok(files)
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = false;
    let mut refresh_projects = Vec::new();
    let mut detail_requests = Vec::new();

    for (project_id, state) in &mut s.project_git {
        if let Some(rx) = &state.load_rx {
            match rx.try_recv() {
                Ok(snap) => {
                    state.load_rx = None;
                    if snap.project_id == *project_id && snap.scope_path == state.scope_path {
                        state.worktrees = snap.worktrees;
                        state.branch = snap.branch;
                        if let Ok(ref list) = snap.commits {
                            let nodes: Vec<GraphNode> = list
                                .iter()
                                .map(|c| GraphNode {
                                    sha: c.sha.clone(),
                                    parents: c.parents.clone(),
                                })
                                .collect();
                            state.graph = graph_rows(nodes)
                                .into_iter()
                                .map(|row| (row.sha.clone(), row))
                                .collect();
                            if state.selected_sha.is_none() {
                                if let Some(first) = list.first() {
                                    state.selected_sha = Some(first.sha.clone());
                                    detail_requests.push((project_id.clone(), first.sha.clone()));
                                }
                            } else if let Some(sha) = &state.selected_sha {
                                if state.detail.as_ref().is_none_or(|(dsha, _)| dsha != sha) {
                                    detail_requests.push((project_id.clone(), sha.clone()));
                                }
                            }
                        }
                        state.commits = Some(snap.commits);
                        state.changes = Some(snap.changes);
                        changed = true;
                    }
                }
                Err(TryRecvError::Disconnected) => state.load_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &state.detail_rx {
            match rx.try_recv() {
                Ok(res) => {
                    state.detail_rx = None;
                    if res.project_id == *project_id && res.scope_path == state.scope_path {
                        state.detail = Some((res.sha, res.detail));
                        changed = true;
                    }
                }
                Err(TryRecvError::Disconnected) => state.detail_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &state.action_rx {
            match rx.try_recv() {
                Ok(res) => {
                    state.action_rx = None;
                    if res.project_id == *project_id && res.scope_path == state.scope_path {
                        state.error = res.error;
                        state.status_note = res.message;
                        if res.clear_commit_message {
                            state.commit_message = TextEdit::new("");
                        }
                        refresh_projects.push(project_id.clone());
                        changed = true;
                    }
                }
                Err(TryRecvError::Disconnected) => state.action_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    for (project_id, sha) in detail_requests {
        if let Some(state) = s.project_git.get_mut(&project_id) {
            let scope_path = state.scope_path.clone();
            let (tx, rx) = mpsc::channel();
            state.detail_rx = Some(rx);
            thread::spawn(move || {
                let git = Git::new(None, HashMap::new());
                let detail = git
                    .commit_detail(sha.clone(), scope_path.clone())
                    .map_err(|e| e.to_string());
                let _ = tx.send(DetailResult {
                    project_id,
                    scope_path,
                    sha,
                    detail,
                });
            });
        }
    }
    for project_id in refresh_projects {
        refresh(s, &project_id);
    }

    changed
}

fn run_git_action(
    s: &mut AppState,
    project_id: &str,
    work: impl FnOnce(&Git, &str) -> Result<Option<String>, String> + Send + 'static,
    clear_commit_message: bool,
) {
    let Some(state) = s.project_git.get_mut(project_id) else {
        return;
    };
    let pid = project_id.to_owned();
    let scope_path = state.scope_path.clone();
    let (tx, rx) = mpsc::channel();
    state.action_rx = Some(rx);
    state.error = None;
    state.status_note = None;
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let outcome = work(&git, &scope_path);
        let result = match outcome {
            Ok(message) => ActionResult {
                project_id: pid,
                scope_path,
                message,
                clear_commit_message,
                error: None,
            },
            Err(error) => ActionResult {
                project_id: pid,
                scope_path,
                message: None,
                clear_commit_message: false,
                error: Some(error),
            },
        };
        let _ = tx.send(result);
    });
}

pub(super) fn view(s: &AppState, project: &flotilla_core::store::CoreProjectRecord) -> El {
    let Some(state) = s.project_git.get(&project.id) else {
        return col()
            .key("project-git")
            .grow(1.0)
            .h_full()
            .center()
            .child(caption("Loading project Git…"));
    };

    let main_scope = state.scope_path == project.root_path;
    let scope_label = if main_scope {
        format!("Main ({})", project.name)
    } else {
        state
            .worktrees
            .iter()
            .find(|w| w.path == state.scope_path)
            .map(|w| w.branch.clone())
            .or_else(|| state.branch.clone())
            .unwrap_or_else(|| state.scope_path.clone())
    };

    let mut top = row()
        .w_full()
        .h(36.0)
        .px(spacing::LARGE)
        .center_y()
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
        .child(
            row()
                .key("project-git-scope")
                .label(&format!("Scope: {scope_label}"))
                .role("button")
                .focusable(true)
                .center_y()
                .gap(4.0)
                .px(7.0)
                .py(3.0)
                .radius(10.0)
                .fill(color(dark::surfaces::ELEVATED))
                .hover_fill(color(dark::stroke::SUBTLE))
                .focus_border(color(dark::accent::OCEAN))
                .child(icon(s, if main_scope { "home" } else { "git-branch" }, 10.0))
                .child(
                    caption(&scope_label)
                        .font(rune::TextStyle::new(11.0, 500.0).family(theme::MONO_CAPTION.family)),
                )
                .child(icon(s, "chevron-down", 8.0))
                .on_press({
                    let id = project.id.clone();
                    move |s: &mut AppState| {
                        if let Some(st) = s.project_git.get_mut(&id) {
                            st.scope_picker_open = !st.scope_picker_open;
                        }
                    }
                }),
        )
        .child(el().w(1.0).h(16.0).fill(color(dark::stroke::SUBTLE)))
        .child(
            row()
                .h_full()
                .child(subtab_button(
                    s,
                    &project.id,
                    "project-git-subtab-changes",
                    "Changes",
                    "file-search",
                    SubTab::Changes,
                    state.subtab == SubTab::Changes,
                ))
                .child(subtab_button(
                    s,
                    &project.id,
                    "project-git-subtab-commits",
                    "Commits",
                    "git-commit-horizontal",
                    SubTab::Commits,
                    state.subtab == SubTab::Commits,
                )),
        )
        .child(el().grow(1.0))
        .child(button("project-git-refresh", "Refresh").on_press({
            let id = project.id.clone();
            move |s: &mut AppState| refresh(s, &id)
        }));

    if state.subtab == SubTab::Changes {
        top = top.child(
            button("project-git-push", "Push")
                .disabled(state.action_rx.is_some())
                .on_press({
                    let id = project.id.clone();
                    let branch = state.branch.clone().unwrap_or_else(|| "HEAD".into());
                    move |s: &mut AppState| {
                        let branch = branch.clone();
                        run_git_action(
                            s,
                            &id,
                            move |git, path| {
                                git.push(branch, path.to_owned())
                                    .map(|()| Some("Pushed branch.".into()))
                                    .map_err(|e| e.to_string())
                            },
                            false,
                        );
                    }
                }),
        );
    }
    if state.subtab == SubTab::Changes {
        top = top.child(
            button("project-git-create-pr", "Create PR")
                .help("Push this branch and open a pull request from its commits")
                .disabled(state.action_rx.is_some())
                .on_press({
                    let id = project.id.clone();
                    let branch = state.branch.clone().unwrap_or_else(|| "HEAD".into());
                    move |s: &mut AppState| {
                        if s.fixture {
                            if let Some(st) = s.project_git.get_mut(&id) {
                                st.error = Some("Pull requests are unavailable in this fixture.".into());
                            }
                            return;
                        }
                        let branch = branch.clone();
                        run_git_action(
                            s,
                            &id,
                            move |git, path| {
                                git.push(branch, path.to_owned()).map_err(|e| e.to_string())?;
                                flotilla_core::project::issues::create_pull_request(path)
                                    .map(|url| Some(format!("Opened pull request {url}")))
                                    .map_err(|e| e.to_string())
                            },
                            false,
                        );
                    }
                }),
        );
    }

    let mut root = col()
        .key(if state.subtab == SubTab::Commits {
            "project-git"
        } else {
            "project-git-changes"
        })
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(top);

    if state.scope_picker_open {
        let mut picker = row()
            .key("project-git-scope-list")
            .w_full()
            .px(spacing::MEDIUM)
            .py(spacing::SMALL)
            .gap(spacing::SMALL)
            .fill(color(dark::surfaces::ELEVATED))
            .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE));
        let mut choices: Vec<(String, String)> = vec![(
            project.root_path.clone(),
            format!("Main · {}", project.name),
        )];
        for wt in &state.worktrees {
            if wt.path != project.root_path {
                choices.push((wt.path.clone(), format!("Worktree · {}", wt.branch)));
            }
        }
        for (path, label) in choices {
            let active = state.scope_path == path;
            let pid = project.id.clone();
            picker = picker.child(
                button(format!("project-git-scope-{label}"), &label)
                    .checked(active)
                    .on_press(move |s: &mut AppState| {
                        if let Some(st) = s.project_git.get_mut(&pid) {
                            st.scope_path = path.clone();
                            st.scope_picker_open = false;
                            st.selected_sha = None;
                            st.detail = None;
                            st.expanded_file = None;
                        }
                        refresh(s, &pid);
                    }),
            );
        }
        root = root.child(picker);
    }

    if let Some(err) = &state.error {
        root = root.child(
            row()
                .w_full()
                .px(spacing::MEDIUM)
                .py(spacing::X_SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .child(caption(err).color(color(dark::diff::REMOVED))),
        );
    } else if let Some(note) = &state.status_note {
        root = root.child(
            row()
                .w_full()
                .px(spacing::MEDIUM)
                .py(spacing::X_SMALL)
                .center_y()
                .gap(spacing::SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .child(caption(note).color(color(dark::diff::ADDED)))
                .children(note.split_whitespace().find(|word| word.starts_with("https://")).map(|url| {
                    let url = url.to_owned();
                    button("project-git-open-pr", "Open").on_press_tx(move |s: &mut AppState, tx| {
                        if let Err(error) = tx.open_url(&url) {
                            s.message = Some(format!("Could not open the pull request: {error}"));
                        }
                    })
                })),
        );
    }

    let body = match state.subtab {
        SubTab::Commits => commits_view(s, project, state),
        SubTab::Changes => changes_view(s, project, state),
    };
    root.child(body)
}

fn subtab_button(
    s: &AppState,
    project_id: &str,
    key: &'static str,
    label: &'static str,
    glyph: &str,
    tab: SubTab,
    active: bool,
) -> El {
    let pid = project_id.to_owned();
    let tint = color(if active {
        dark::text::PRIMARY
    } else {
        dark::text::MUTED
    });
    col()
        .key(key)
        .label(label)
        .role("button")
        .focusable(true)
        .checked(active)
        .h_full()
        .px(spacing::SMALL + 2.0)
        .focus_border(color(dark::accent::OCEAN))
        .child(el().grow(1.0))
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(icon(s, glyph, 11.0).pixels_tint(tint))
                .child(
                    caption(label)
                        .font(rune::TextStyle::new(
                            theme::CAPTION.size,
                            if active { 600.0 } else { 400.0 },
                        ).family(theme::BODY.family))
                        .color(tint),
                ),
        )
        .child(el().grow(1.0))
        .child(el().w_full().h(2.0).fill(if active {
            color(dark::accent::OCEAN)
        } else {
            rune::Color::TRANSPARENT
        }))
        .on_press(move |s: &mut AppState| {
            if let Some(st) = s.project_git.get_mut(&pid) {
                st.subtab = tab;
            }
        })
}

fn lane_color(index: i64) -> rune::Color {
    let idx = index.rem_euclid(theme::GRAPH_LANE_COLORS.len() as i64) as usize;
    color(theme::GRAPH_LANE_COLORS[idx])
}

fn lane_gutter(graph_row: Option<&GraphRow>, row_height: f32) -> El {
    const LANE_PITCH: f32 = 14.0;
    const NODE_SIZE: f32 = 8.0;
    let Some(grow) = graph_row else {
        return el().w(16.0).h(row_height);
    };
    let lane_count = grow.lane_count.max(1) as f32;
    let width = (lane_count * LANE_PITCH + 6.0).min(120.0);
    let mid_y = row_height * 0.5;
    let mut gutter = el().w(width).h(row_height);

    for seg in &grow.segments {
        let seg_color = lane_color(seg.color_index);
        let from_x = seg.from_lane as f32 * LANE_PITCH + LANE_PITCH * 0.5;
        let to_x = seg.to_lane as f32 * LANE_PITCH + LANE_PITCH * 0.5;
        match seg.kind {
            GraphSegmentKind::PassThrough => {
                gutter = gutter.child(
                    el().size(2.0, row_height)
                        .absolute(from_x - 1.0, 0.0)
                        .fill(seg_color.alpha(0.75)),
                );
            }
            GraphSegmentKind::Incoming => {
                gutter = gutter.child(
                    el().size(2.0, mid_y)
                        .absolute(from_x - 1.0, 0.0)
                        .fill(seg_color.alpha(0.8)),
                );
                if (to_x - from_x).abs() > 0.5 {
                    let left = from_x.min(to_x);
                    let span = (to_x - from_x).abs();
                    gutter = gutter.child(
                        el().size(span, 2.0)
                            .absolute(left, mid_y - 1.0)
                            .fill(seg_color.alpha(0.8)),
                    );
                }
            }
            GraphSegmentKind::Outgoing => {
                gutter = gutter.child(
                    el().size(2.0, mid_y)
                        .absolute(to_x - 1.0, mid_y)
                        .fill(seg_color.alpha(0.8)),
                );
                if (to_x - from_x).abs() > 0.5 {
                    let left = from_x.min(to_x);
                    let span = (to_x - from_x).abs();
                    gutter = gutter.child(
                        el().size(span, 2.0)
                            .absolute(left, mid_y - 1.0)
                            .fill(seg_color.alpha(0.8)),
                    );
                }
            }
        }
    }

    let node_x = grow.lane as f32 * LANE_PITCH + LANE_PITCH * 0.5 - NODE_SIZE * 0.5;
    let node_y = mid_y - NODE_SIZE * 0.5;
    gutter.child(
        el().size(NODE_SIZE, NODE_SIZE)
            .absolute(node_x, node_y)
            .radius(NODE_SIZE * 0.5)
            .fill(lane_color(grow.color_index))
            .border(1.5, color(dark::surfaces::CANVAS)),
    )
}

fn commits_view(
    _s: &AppState,
    project: &flotilla_core::store::CoreProjectRecord,
    state: &ProjectGitState,
) -> El {
    let query = state.search.text.trim().to_lowercase();
    let pid = project.id.clone();
    let drag_pid = project.id.clone();

    let mut left = col()
        .key("project-git-commits")
        .w(state.split_width.clamp(280.0, 640.0))
        .min_w(280.0)
        .h_full()
        .border_sides([0.0, borders::THIN, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .child(
            row().w_full().padding(spacing::SMALL).child(
                text_input(&state.search, theme::BODY)
                    .placeholder("Filter commits…", color(dark::text::MUTED))
                    .key("project-git-search")
                    .w_full()
                    .padding(spacing::SMALL)
                    .fill(color(dark::surfaces::ELEVATED))
                    .radius(radii::SMALL)
                    .on_edit(move |s: &mut AppState| {
                        &mut s
                            .project_git
                            .get_mut(&pid)
                            .expect("project_git exists when editing search")
                            .search
                    }),
            ),
        );

    let list = match &state.commits {
        None => col().grow(1.0).center().child(caption("Loading commits…")),
        Some(Err(err)) => col()
            .grow(1.0)
            .center()
            .padding(spacing::MEDIUM)
            .child(caption(format!("Git error: {err}"))),
        Some(Ok(commits)) => {
            let filtered: Vec<&GitCommit> = commits
                .iter()
                .filter(|c| {
                    query.is_empty()
                        || c.subject.to_lowercase().contains(&query)
                        || c.short_sha.to_lowercase().contains(&query)
                        || c.author_name.to_lowercase().contains(&query)
                })
                .collect();
            if filtered.is_empty() {
                col()
                    .grow(1.0)
                    .center()
                    .child(caption("No matching commits"))
            } else {
                let mut scroll = col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec::default());
                for commit in filtered {
                    let selected = state.selected_sha.as_deref() == Some(&commit.sha);
                    let sha = commit.sha.clone();
                    let row_height = 52.0;
                    let mut meta = row()
                        .w_full()
                        .center_y()
                        .gap(spacing::X_SMALL)
                        .child(
                            caption(&commit.short_sha)
                                .font(theme::MONO_CAPTION)
                                .color(color(dark::accent::OCEAN)),
                        )
                        .child(caption(&commit.author_name).grow(1.0).truncate());
                    if commit.stat.additions > 0 || commit.stat.deletions > 0 {
                        meta = meta.child(
                            caption(format!(
                                "+{}/-{}",
                                commit.stat.additions, commit.stat.deletions
                            ))
                            .font(theme::MONO_CAPTION)
                            .color(color(dark::text::MUTED)),
                        );
                    }
                    let mut text_col = col()
                        .grow(1.0)
                        .min_w(0.0)
                        .py(spacing::X_SMALL)
                        .gap(2.0)
                        .child(meta)
                        .child(text(&commit.subject).w_full().truncate());
                    if !commit.refs.is_empty() {
                        let mut refs_row = row().w_full().gap(4.0);
                        for git_ref in commit.refs.iter().take(2) {
                            refs_row = refs_row.child(
                                caption(&git_ref.name)
                                    .font(theme::MONO_CAPTION)
                                    .px(4.0)
                                    .py(1.0)
                                    .radius(3.0)
                                    .fill(color(dark::accent::OCEAN).alpha(0.16))
                                    .color(color(dark::accent::OCEAN)),
                            );
                        }
                        text_col = text_col.child(refs_row);
                    }
                    scroll = scroll.child(
                        row()
                            .key(format!("project-git-row-{}", commit.short_sha))
                            .role("button")
                            .focusable(true)
                            .w_full()
                            .min_h(row_height)
                            .pr(spacing::MEDIUM)
                            .pl(spacing::X_SMALL)
                            .gap(spacing::X_SMALL)
                            .center_y()
                            .fill(color(if selected {
                                dark::surfaces::ELEVATED
                            } else {
                                dark::surfaces::CANVAS
                            }))
                            .hover_fill(color(dark::surfaces::PANEL))
                            .border_sides(
                                [0.0, 0.0, borders::HAIRLINE, 0.0],
                                color(dark::stroke::SUBTLE),
                            )
                            .child(lane_gutter(state.graph.get(&commit.sha), row_height))
                            .child(text_col)
                            .on_press(move |s: &mut AppState| load_detail(s, &sha)),
                    );
                }
                scroll
            }
        }
    };

    left = left.child(list);

    let splitter = el()
        .key("project-git-splitter")
        .w(5.0)
        .h_full()
        .cursor(rune::Cursor::ResizeEw)
        .hover_fill(color(dark::accent::OCEAN).alpha(0.35))
        .on_drag(move |s: &mut AppState, drag, tx| {
            let Some(pg) = s.project_git.get_mut(&drag_pid) else {
                return;
            };
            match drag.phase {
                Phase::Down => drag.data = pg.split_width,
                Phase::Move => {
                    pg.split_width = (drag.data + drag.dx).clamp(280.0, 640.0);
                    tx.instant();
                }
                Phase::Up if drag.cancelled() => pg.split_width = drag.data,
                Phase::Up => {}
            }
        });

    let right = match &state.detail {
        None => col()
            .key("project-git-detail")
            .grow(1.0)
            .h_full()
            .center()
            .child(caption("Select a commit to inspect its changes.")),
        Some((_, Err(err))) => col()
            .key("project-git-detail")
            .grow(1.0)
            .h_full()
            .center()
            .padding(spacing::MEDIUM)
            .child(caption(format!("Couldn't load commit: {err}"))),
        Some((_, Ok(detail))) => {
            let mut panel = col()
                .key("project-git-detail")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .padding(spacing::MEDIUM)
                .gap(spacing::SMALL)
                .scroll(rune::ScrollSpec::default())
                .child(
                    row()
                        .w_full()
                        .gap(spacing::SMALL)
                        .center_y()
                        .child(
                            caption(&detail.commit.sha)
                                .font(theme::MONO_CAPTION)
                                .color(color(dark::accent::OCEAN)),
                        )
                        .child(el().grow(1.0))
                        .child(button("project-git-copy-sha", "Copy SHA").on_press({
                            let sha = detail.commit.sha.clone();
                            move |s: &mut AppState| {
                                s.message = Some(format!("SHA: {sha}"));
                            }
                        })),
                )
                .child(text(&detail.commit.subject).font(rune::TextStyle {
                    weight: 600.0,
                    ..theme::BODY
                }))
                .child(caption(format!(
                    "{} <{}>",
                    detail.commit.author_name, detail.commit.author_email
                )));
            if !detail.commit.body.trim().is_empty() {
                panel = panel.child(caption(&detail.commit.body).wrap());
            }
            panel = panel.child(
                el().w_full()
                    .h(borders::THIN)
                    .fill(color(dark::stroke::SUBTLE)),
            );
            for file in &detail.files {
                panel = panel.child(
                    row()
                        .key(format!("project-git-detail-file-{}", file.path))
                        .w_full()
                        .gap(spacing::SMALL)
                        .py(4.0)
                        .child(caption(format!("{:?}", file.kind)).font(theme::MONO_CAPTION))
                        .child(caption(&file.path).grow(1.0).truncate())
                        .child(
                            caption(format!("{} hunks", file.hunks.len()))
                                .font(theme::MONO_CAPTION),
                        ),
                );
            }
            panel
        }
    };

    row()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(left)
        .child(splitter)
        .child(right)
}

fn changes_view(
    _s: &AppState,
    project: &flotilla_core::store::CoreProjectRecord,
    state: &ProjectGitState,
) -> El {
    let pid = project.id.clone();
    let pending = state.action_rx.is_some();

    let list = match &state.changes {
        None => col()
            .grow(1.0)
            .center()
            .child(caption("Reading repository changes…")),
        Some(Err(err)) => col()
            .grow(1.0)
            .center()
            .padding(spacing::MEDIUM)
            .child(caption(format!("Git error: {err}"))),
        Some(Ok(files)) if files.is_empty() => col()
            .key("project-git-empty")
            .grow(1.0)
            .center()
            .child(text("Working Tree Clean"))
            .child(caption("No uncommitted changes in this scope.")),
        Some(Ok(files)) => {
            let mut scroll = col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default());
            for (path, entry) in files {
                let stage_label = if entry.staged { "Unstage" } else { "Stage" };
                let path_for_stage = path.clone();
                let path_for_expand = path.clone();
                let pid_stage = pid.clone();
                let pid_expand = pid.clone();
                let staged = entry.staged;
                let expanded = state.expanded_file.as_deref() == Some(path.as_str());
                scroll = scroll.child(
                    row()
                        .key(format!("project-git-file-{path}"))
                        .w_full()
                        .px(spacing::MEDIUM)
                        .py(spacing::SMALL)
                        .gap(spacing::SMALL)
                        .center_y()
                        .border_sides(
                            [0.0, 0.0, borders::HAIRLINE, 0.0],
                            color(dark::stroke::SUBTLE),
                        )
                        .child(
                            button(format!("project-git-stage-{path}"), stage_label)
                                .disabled(pending)
                                .on_press(move |s: &mut AppState| {
                                    let p = path_for_stage.clone();
                                    run_git_action(
                                        s,
                                        &pid_stage,
                                        move |git, repo| {
                                            if staged {
                                                git.unstage(vec![p], repo.to_owned())
                                            } else {
                                                git.stage(vec![p], repo.to_owned())
                                            }
                                            .map(|()| None)
                                            .map_err(|e| e.to_string())
                                        },
                                        false,
                                    );
                                }),
                        )
                        .child(
                            button(format!("project-git-toggle-{path}"), path)
                                .grow(1.0)
                                .on_press(move |s: &mut AppState| {
                                    if let Some(st) = s.project_git.get_mut(&pid_expand) {
                                        st.expanded_file = if st.expanded_file.as_deref()
                                            == Some(&path_for_expand)
                                        {
                                            None
                                        } else {
                                            Some(path_for_expand.clone())
                                        };
                                    }
                                }),
                        )
                        .child(caption(format!("{:?}", entry.kind)).font(theme::MONO_CAPTION)),
                );
                if expanded {
                    for diff in &entry.diffs {
                        scroll = scroll
                            .child(super::inspector::diff_file(diff, None).padding(spacing::SMALL));
                    }
                }
            }
            scroll
        }
    };

    let has_staged = state
        .changes
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .is_some_and(|files| files.values().any(|f| f.staged));
    let can_commit = has_staged && !state.commit_message.text.trim().is_empty() && !pending;
    let pid_msg = pid.clone();
    let pid_commit = pid.clone();
    let message = state.commit_message.text.clone();

    col().grow(1.0).min_h(0.0).w_full().child(list).child(
        row()
            .w_full()
            .padding(spacing::MEDIUM)
            .gap(spacing::SMALL)
            .fill(color(dark::surfaces::PANEL))
            .border_sides([borders::THIN, 0.0, 0.0, 0.0], color(dark::stroke::SUBTLE))
            .child(
                text_input(&state.commit_message, theme::BODY)
                    .placeholder("Commit message…", color(dark::text::MUTED))
                    .key("project-git-commit-message")
                    .grow(1.0)
                    .padding(spacing::SMALL)
                    .fill(color(dark::surfaces::ELEVATED))
                    .radius(radii::SMALL)
                    .on_edit(move |s: &mut AppState| {
                        &mut s
                            .project_git
                            .get_mut(&pid_msg)
                            .expect("project_git exists when editing commit message")
                            .commit_message
                    }),
            )
            .child(
                button("project-git-commit", "Commit")
                    .disabled(!can_commit)
                    .on_press(move |s: &mut AppState| {
                        let msg = message.clone();
                        // Only a session's own worktree names one session: the main checkout
                        // can host several sessions, or none.
                        let scope = s.project_git.get(&pid_commit).map(|state| state.scope_path.clone());
                        let session = scope.and_then(|scope| {
                            s.sessions
                                .iter()
                                .find(|session| session.worktree.as_ref().is_some_and(|w| w.worktree_path == scope))
                                .map(|session| session.id.clone())
                        });
                        let env = s.commit_environment(session.as_deref());
                        run_git_action(
                            s,
                            &pid_commit,
                            move |git, repo| {
                                git.commit(msg, repo.to_owned(), env)
                                    .map(|()| Some("Committed staged changes.".into()))
                                    .map_err(|e| e.to_string())
                            },
                            true,
                        );
                    }),
            ),
    )
}
