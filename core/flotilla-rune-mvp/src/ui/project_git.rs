//! Project › Git: Changes (Mac `DiffPanelView`) and Commits (Mac `ProjectGraphView` beside
//! `CommitDetailView`), with the repository / worktree scope picker of `ProjectGitView`.

use super::*;
use flotilla_core::git::{
    graph_rows, DiffStage, FileDiff, FileDiffHunk, Git, GitBranch, GitChangesSnapshot, GitCommit,
    GitCommitDetail, GitCommitRefKind, GitFileChangeKind, GitWorktree, GraphNode, GraphRow,
    GraphSegmentKind,
};
use rune::Phase;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SubTab {
    #[default]
    Commits,
    Changes,
}

/// Who helped make a commit (Mac `CommitAttribution`).
#[derive(Clone)]
pub(crate) struct Attribution {
    agent: AgentKind,
    model: Option<String>,
    session_title: Option<String>,
    prompt: Option<String>,
    explanation: &'static str,
}

struct Snapshot {
    project_id: String,
    scope_path: String,
    worktrees: Vec<GitWorktree>,
    branch: Option<String>,
    branches: Vec<GitBranch>,
    unpushed: HashSet<String>,
    remote: Option<String>,
    attributions: HashMap<String, Attribution>,
    commits: Result<Vec<GitCommit>, String>,
    changes: Result<GitChangesSnapshot, String>,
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
    branches: Vec<GitBranch>,
    unpushed: HashSet<String>,
    remote: Option<String>,
    attributions: HashMap<String, Attribution>,
    branch_filter: Option<String>,
    pub(crate) split_width: f32,
    pub(crate) changes: Option<Result<GitChangesSnapshot, String>>,
    pub(crate) search: TextEdit,
    pub(crate) selected_sha: Option<String>,
    pub(crate) detail: Option<(String, Result<GitCommitDetail, String>)>,
    /// Expanded rows: `commit:<path>` in the detail, `<stage>:<path>` in Changes.
    expanded: HashSet<String>,
    collapsed_sections: HashSet<&'static str>,
    changelog_menu: bool,
    /// The tip seen when Commits was last left, read once per visit (Mac `previouslySeenSHA`).
    seen: Option<String>,
    seen_captured: bool,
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
            branches: Vec::new(),
            unpushed: HashSet::new(),
            remote: None,
            attributions: HashMap::new(),
            branch_filter: None,
            split_width: 640.0,
            changes: None,
            search: TextEdit::new(""),
            selected_sha: None,
            detail: None,
            expanded: HashSet::new(),
            collapsed_sections: HashSet::new(),
            changelog_menu: false,
            seen: None,
            seen_captured: false,
            commit_message: TextEdit::new(""),
            error: None,
            status_note: None,
            scope_picker_open: false,
            load_rx: None,
            detail_rx: None,
            action_rx: None,
        }
    }

    fn loaded_commits(&self) -> &[GitCommit] {
        match &self.commits {
            Some(Ok(commits)) => commits,
            _ => &[],
        }
    }

    /// Mac `recomputeFilteredRows`: reachable from the chosen branch tip, then the search.
    fn filtered(&self) -> Vec<&GitCommit> {
        let commits = self.loaded_commits();
        let reachable = self.branch_filter.as_ref().and_then(|name| {
            let tip = self
                .branches
                .iter()
                .find(|branch| &branch.name == name)
                .map(|branch| branch.tip_sha.clone())
                .or_else(|| {
                    commits
                        .iter()
                        .find(|c| c.refs.iter().any(|r| &r.name == name))
                        .map(|c| c.sha.clone())
                })?;
            let by_sha: HashMap<&str, &GitCommit> =
                commits.iter().map(|c| (c.sha.as_str(), c)).collect();
            let mut seen = HashSet::new();
            let mut frontier = vec![tip];
            while let Some(sha) = frontier.pop() {
                if !seen.insert(sha.clone()) {
                    continue;
                }
                if let Some(commit) = by_sha.get(sha.as_str()) {
                    frontier.extend(commit.parents.iter().cloned());
                }
            }
            Some(seen)
        });
        let query = self.search.text.trim().to_lowercase();
        commits
            .iter()
            .filter(|c| reachable.as_ref().is_none_or(|set| set.contains(&c.sha)))
            .filter(|c| {
                query.is_empty()
                    || c.subject.to_lowercase().contains(&query)
                    || c.author_name.to_lowercase().contains(&query)
                    || c.author_email.to_lowercase().contains(&query)
                    || c.sha.to_lowercase().starts_with(&query)
                    || c.body.to_lowercase().contains(&query)
            })
            .collect()
    }

    /// Mac `recomputeNewCommits`: everything above the last seen tip, or nothing on a first visit.
    fn new_commits(&self, highlight: bool) -> HashSet<String> {
        let (true, Some(seen)) = (highlight, &self.seen) else {
            return HashSet::new();
        };
        let commits = self.loaded_commits();
        let end = commits.iter().position(|c| &c.sha == seen).unwrap_or(commits.len());
        commits[..end].iter().map(|c| c.sha.clone()).collect()
    }
}

const LAST_SEEN_FILE: &str = "git-last-seen.json";

fn read_last_seen(support_dir: &str) -> HashMap<String, String> {
    std::fs::read(Path::new(support_dir).join(LAST_SEEN_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Mac `markAllAsSeen`: remember the tip so the next visit marks only what landed since.
pub(crate) fn mark_seen(s: &mut AppState, project_id: &str) {
    if !s.settings.values.git.highlight_unseen_commits {
        return;
    }
    let support = s.service.tmux.support_dir.clone();
    let fixture = s.fixture;
    let Some(state) = s.project_git.get_mut(project_id) else {
        return;
    };
    let Some(tip) = state.loaded_commits().first().map(|c| c.sha.clone()) else {
        return;
    };
    state.seen = Some(tip.clone());
    if fixture {
        return;
    }
    let mut all = read_last_seen(&support);
    if all.get(&state.scope_path) == Some(&tip) {
        return;
    }
    all.insert(state.scope_path.clone(), tip);
    let path = Path::new(&support).join(LAST_SEEN_FILE);
    let temp = path.with_extension("tmp");
    let result = serde_json::to_vec(&all)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&temp, bytes))
        .and_then(|()| std::fs::rename(&temp, &path));
    if let Err(error) = result {
        s.message = Some(format!("Could not remember seen commits: {error}"));
    }
}

/// Leaving the Commits view advances the seen marker, as the Mac's `onDisappear` does.
pub(crate) fn leave(s: &mut AppState, project_id: &str) {
    if s.project_git.get(project_id).is_some_and(|st| st.subtab == SubTab::Commits) {
        mark_seen(s, project_id);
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
            if *worktree != state.scope_path {
                state.scope_path = worktree.clone();
                state.seen_captured = false;
            }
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
    let support_dir = s.service.tmux.support_dir.clone();
    let sessions = s.sessions.clone();
    let Some(state) = s.project_git.get_mut(project_id) else {
        return;
    };
    let project_id = project_id.to_owned();
    let scope_path = state.scope_path.clone();
    let (tx, rx) = mpsc::channel();
    state.load_rx = Some(rx);
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let path = || scope_path.clone();
        let commits = git.log_graph(path(), 0, 120).map_err(|e| e.to_string());
        let attributions = commits
            .as_ref()
            .map(|list| attributions(&git, &support_dir, &scope_path, list, &sessions))
            .unwrap_or_default();
        let mut branches = git.branches(path()).unwrap_or_default();
        // Mac `ordered`: current first, then local before remote, then by name.
        branches.sort_by(|a, b| {
            b.is_current
                .cmp(&a.is_current)
                .then(a.is_remote.cmp(&b.is_remote))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let snapshot = Snapshot {
            worktrees: git.list_worktrees(path()).unwrap_or_default(),
            branch: git.current_branch(path()).ok(),
            branches,
            unpushed: git.unpushed_shas(path(), None).unwrap_or_default().into_iter().collect(),
            remote: git.remote_url(path()).ok().flatten(),
            attributions,
            commits,
            changes: git.changes(path()).map_err(|e| e.to_string()),
            project_id,
            scope_path,
        };
        let _ = tx.send(snapshot);
    });
}

/// Mac `loadAttributions`, minus the author-identity and session-branch guesses: the
/// `flotilla-agent` trailer, then what Flotilla recorded, which outranks it.
fn attributions(
    git: &Git,
    support_dir: &str,
    repo: &str,
    commits: &[GitCommit],
    sessions: &[flotilla_core::store::CoreSessionRecord],
) -> HashMap<String, Attribution> {
    let mut map = HashMap::new();
    for commit in commits {
        let Some(agent) = commit.trailers.get("flotilla-agent").and_then(|raw| trailer_agent(raw)) else {
            continue;
        };
        let session = commit
            .trailers
            .get("flotilla-session")
            .and_then(|id| sessions.iter().find(|s| s.id.eq_ignore_ascii_case(id)));
        map.insert(
            commit.sha.clone(),
            Attribution {
                agent,
                model: None,
                session_title: session.map(|s| s.title.clone()),
                prompt: session.map(|s| s.goal.clone()),
                explanation: "Recorded in the commit by Flotilla",
            },
        );
    }
    let support = Path::new(support_dir);
    if let Ok(store) = flotilla_core::store::CoreSessionStore::open_path(&support.join("sessions.sqlite")) {
        let shas: Vec<String> = commits.iter().map(|c| c.sha.clone()).collect();
        for (sha, found) in flotilla_core::git::attribution::attributions(&store, git, support, &shas, repo, sessions) {
            use flotilla_core::git::attribution::Source;
            map.insert(
                sha,
                Attribution {
                    agent: found.agent,
                    model: found.model,
                    session_title: found.session_title,
                    prompt: found.prompt,
                    explanation: match found.source {
                        Source::Repository => "Recorded in the repository",
                        Source::ThisComputer if cfg!(target_os = "macos") => "Recorded on this Mac",
                        Source::ThisComputer => "Recorded on this computer",
                    },
                },
            );
        }
    }
    map
}

fn trailer_agent(raw: &str) -> Option<AgentKind> {
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claudecode" => AgentKind::ClaudeCode,
        "codex" | "codex-cli" | "codexcli" => AgentKind::CodexCli,
        "opencode" | "open-code" => AgentKind::OpenCode,
        "antigravity" => AgentKind::Antigravity,
        "cursor" | "cursor-agent" | "cursoragent" => AgentKind::CursorAgent,
        _ => return None,
    })
}

fn select_commit(s: &mut AppState, project_id: &str, sha: &str) {
    let Some(state) = s.project_git.get_mut(project_id) else {
        return;
    };
    state.selected_sha = Some(sha.to_owned());
    state.changelog_menu = false;
    if state.detail.as_ref().is_some_and(|(d, _)| d == sha) {
        return;
    }
    let scope_path = state.scope_path.clone();
    let (project_id, sha) = (project_id.to_owned(), sha.to_owned());
    let (tx, rx) = mpsc::channel();
    state.detail_rx = Some(rx);
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let detail = git.commit_detail(sha.clone(), scope_path.clone()).map_err(|e| e.to_string());
        let _ = tx.send(DetailResult { project_id, scope_path, sha, detail });
    });
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = false;
    let mut refresh_projects = Vec::new();
    let mut detail_requests = Vec::new();
    let highlight = s.settings.values.git.highlight_unseen_commits;
    let support = s.service.tmux.support_dir.clone();
    let fixture = s.fixture;

    for (project_id, state) in &mut s.project_git {
        if let Some(rx) = &state.load_rx {
            match rx.try_recv() {
                Ok(snap) => {
                    state.load_rx = None;
                    if snap.project_id == *project_id && snap.scope_path == state.scope_path {
                        state.worktrees = snap.worktrees;
                        state.branch = snap.branch;
                        state.branches = snap.branches;
                        state.unpushed = snap.unpushed;
                        state.remote = snap.remote;
                        state.attributions = snap.attributions;
                        if highlight && !state.seen_captured {
                            state.seen_captured = true;
                            state.seen = if fixture {
                                None
                            } else {
                                read_last_seen(&support).remove(&state.scope_path)
                            };
                        }
                        if let Ok(list) = &snap.commits {
                            let keep = state
                                .selected_sha
                                .as_ref()
                                .filter(|sha| list.iter().any(|c| &c.sha == *sha))
                                .cloned();
                            if let Some(sha) = keep.or_else(|| list.first().map(|c| c.sha.clone())) {
                                detail_requests.push((project_id.clone(), sha));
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
        select_commit(s, &project_id, &sha);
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
        let git = Git::new(None, HashMap::from([("GIT_LITERAL_PATHSPECS".into(), "1".into())]));
        let (message, error) = match work(&git, &scope_path) {
            Ok(message) => (message, None),
            Err(error) => (None, Some(error)),
        };
        let clear_commit_message = clear_commit_message && error.is_none();
        let _ = tx.send(ActionResult { project_id: pid, scope_path, message, clear_commit_message, error });
    });
}

/// Called from the discard confirmation.
pub(crate) fn discard(s: &mut AppState, project_id: &str, path: &str, untracked: bool) {
    let path = path.to_owned();
    run_git_action(
        s,
        project_id,
        move |git, repo| git.discard_file(path, repo.to_owned(), untracked).map(|()| None).map_err(|e| e.to_string()),
        false,
    );
}

// MARK: - Shared pieces

const CAPTION2: rune::TextStyle = rune::TextStyle::new(10.0, 400.0).family(theme::BODY.family);

fn caps(label: &str) -> El {
    caption(label.to_uppercase())
        .font(rune::TextStyle::new(10.0, 600.0).tracking(0.6).family(theme::BODY.family))
        .color(color(dark::text::MUTED))
}

fn mono(size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle::new(size, weight).family(theme::MONO_CAPTION.family)
}

fn hairline() -> El {
    el().w_full().h(borders::THIN).fill(color(dark::stroke::SUBTLE))
}

/// Mac `GraphPalette.lanes` (dark).
const LANES: [u32; 8] = [0x59B8FA, 0xF57342, 0x4AD1A8, 0xBD99FC, 0xF7C25C, 0xFA7DB3, 0x8FD470, 0x99ADD1];

fn lane_color(index: i64) -> rune::Color {
    theme::color(LANES[index.rem_euclid(LANES.len() as i64) as usize])
}

/// Mac `ProjectMark.tint(forKey:)`: a stable hash of the key picks one of six tints.
fn identity_tint(key: &str) -> rune::Color {
    const TINTS: [u32; 6] = [
        dark::status::WORKING,
        dark::status::REVIEW,
        dark::accent::OCEAN,
        0xC7A6F2,
        0xEDBD6B,
        0x9EC7A8,
    ];
    let hash = key.chars().fold(0i64, |hash, c| hash.wrapping_mul(31).wrapping_add(c as i64));
    theme::color(TINTS[(hash.unsigned_abs() % TINTS.len() as u64) as usize])
}

fn identity_mark(name: &str, key: &str, size: f32) -> El {
    let tint = identity_tint(key);
    el().size(size, size)
        .center()
        .radius(size * 0.22)
        .fill(tint.alpha(0.16))
        .border(borders::HAIRLINE, tint.alpha(0.38))
        .child(
            text(name.chars().next().unwrap_or('?').to_uppercase().to_string())
                .font(rune::TextStyle::new(size * 0.5, 700.0).family(theme::BODY.family))
                .color(tint),
        )
}

/// Mac `DiffStatBadge` (chips): tinted capsules, nothing for a clean stat.
pub(super) fn stat_chips(stat: &GitDiffStat) -> El {
    let chip = |label: String, ink: u32| {
        caption(label)
            .font(mono(11.0, 600.0))
            .color(color(ink))
            .px(6.0)
            .py(2.0)
            .radius(9.0)
            .fill(color(ink).alpha(0.16))
    };
    row()
        .gap(spacing::X_SMALL)
        .children((stat.additions > 0).then(|| chip(format!("+{}", stat.additions), dark::status::WORKING)))
        .children((stat.deletions > 0).then(|| chip(format!("−{}", stat.deletions), dark::status::CRASHED)))
}

/// Mac `CommitRefChip`.
fn ref_chip(s: &AppState, label: &str, glyph: &str, ink: rune::Color, max_w: Option<f32>) -> El {
    let mut label = caption(flotilla_core::domain::branch_display_name(label.to_owned()))
        .font(mono(9.0, 500.0))
        .color(ink)
        .truncate_middle();
    if let Some(width) = max_w {
        label = label.max_w(width);
    }
    row()
        .center_y()
        .gap(3.0)
        .px(5.0)
        .py(1.5)
        .radius(8.0)
        .fill(ink.alpha(0.14))
        .child(icon(s, glyph, 8.0).pixels_tint(ink))
        .child(label)
}

fn commit_ref_chip(s: &AppState, git_ref: &flotilla_core::git::GitCommitRef, max_w: Option<f32>) -> El {
    let (glyph, ink) = match git_ref.kind {
        GitCommitRefKind::Head => ("navigation", color(dark::accent::OCEAN)),
        GitCommitRefKind::LocalBranch => ("git-branch", color(dark::accent::OCEAN)),
        GitCommitRefKind::RemoteBranch => ("cloud", color(dark::text::MUTED)),
        GitCommitRefKind::Tag => ("tag", color(dark::status::REVIEW)),
    };
    ref_chip(s, &git_ref.name, glyph, ink, max_w).help(&git_ref.name)
}

/// Mac `FileChangeKindBadge`.
fn kind_badge(kind: GitFileChangeKind, size: f32) -> El {
    use GitFileChangeKind::*;
    let (mark, ink) = match kind {
        Added => ("A", dark::diff::ADDED),
        Deleted => ("D", dark::diff::REMOVED),
        Modified => ("M", dark::status::WAITING),
        Renamed => ("R", dark::status::REVIEW),
        Copied => ("C", dark::status::REVIEW),
        TypeChanged => ("T", dark::accent::OCEAN),
        Unmerged => ("U", dark::accent::OCEAN),
    };
    el().size(size, size)
        .center()
        .radius(4.0)
        .fill(color(ink).alpha(0.16))
        .child(caption(mark).font(mono(size * 0.6, 700.0)).color(color(ink)))
}

/// Mac `CommitHunkView`: header strip, then tinted unified lines.
fn hunks_view(hunks: &[FileDiffHunk]) -> El {
    let mut body = col().w_full();
    for hunk in hunks {
        body = body.child(
            caption(&hunk.header)
                .font(mono(10.0, 400.0))
                .color(color(dark::text::MUTED))
                .w_full()
                .truncate()
                .px(spacing::LARGE)
                .py(3.0)
                .fill(color(dark::surfaces::ELEVATED)),
        );
        for line in &hunk.lines {
            let (ink, surface) = if line.starts_with('+') {
                (color(dark::diff::ADDED), color(dark::diff::ADDED).alpha(0.10))
            } else if line.starts_with('-') {
                (color(dark::diff::REMOVED), color(dark::diff::REMOVED).alpha(0.10))
            } else {
                (color(dark::text::SECONDARY), rune::Color::TRANSPARENT)
            };
            body = body.child(
                caption(if line.is_empty() { " " } else { line })
                    .font(mono(11.0, 400.0))
                    .color(ink)
                    .w_full()
                    .wrap_anywhere()
                    .px(spacing::LARGE)
                    .py(0.5)
                    .fill(surface),
            );
        }
    }
    body
}

fn file_stat(hunks: &[FileDiffHunk]) -> GitDiffStat {
    super::inspector::stats(hunks.iter())
}

/// Turns a remote into the commit's web page (Mac `GitService.webURL`). Credentials are dropped.
fn web_url(remote: &str, sha: &str) -> Option<String> {
    let remote = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    let base = if let Some(rest) = remote.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        format!("https://{host}/{path}")
    } else if let Some(rest) = remote.strip_prefix("ssh://") {
        let rest = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
        let (host, path) = rest.split_once('/')?;
        format!("https://{}/{path}", host.split(':').next()?)
    } else if let Some((scheme, rest)) = remote.split_once("://").filter(|(s, _)| matches!(*s, "https" | "http")) {
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        format!("{scheme}://{host}/{path}")
    } else {
        return None;
    };
    Some(format!("{base}/commit/{sha}"))
}

// MARK: - Page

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
            .map(flotilla_core::domain::branch_display_name)
            .unwrap_or_else(|| state.scope_path.clone())
    };

    let top = row()
        .w_full()
        .h(30.0)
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
                .child(caption(&scope_label).font(mono(11.0, 500.0)))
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
                .grow(1.0)
                .h_full()
                .child(subtab_button(s, &project.id, "project-git-subtab-changes", "Changes", "file-search", SubTab::Changes, state.subtab))
                .child(subtab_button(s, &project.id, "project-git-subtab-commits", "Commits", "git-commit-horizontal", SubTab::Commits, state.subtab)),
        );

    let mut root = col()
        .key(if state.subtab == SubTab::Commits { "project-git" } else { "project-git-changes" })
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
        let mut choices: Vec<(String, String)> =
            vec![(project.root_path.clone(), format!("Main · {}", project.name))];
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
                        leave(s, &pid);
                        if let Some(st) = s.project_git.get_mut(&pid) {
                            st.scope_path = path.clone();
                            st.scope_picker_open = false;
                            st.selected_sha = None;
                            st.detail = None;
                            st.branch_filter = None;
                            st.expanded.clear();
                            st.seen_captured = false;
                        }
                        refresh(s, &pid);
                    }),
            );
        }
        root = root.child(picker);
    }

    if let Some(err) = &state.error {
        root = root.child(banner(s, err, "alert-triangle", dark::status::CRASHED, None));
    } else if let Some(note) = &state.status_note {
        let url = note.split_whitespace().find(|word| word.starts_with("https://")).map(str::to_owned);
        root = root.child(banner(s, note, "check", dark::diff::ADDED, url));
    }

    root.child(match state.subtab {
        SubTab::Commits => commits_view(s, project, state),
        SubTab::Changes => changes_view(s, project, state),
    })
}

fn banner(s: &AppState, message: &str, glyph: &str, ink: u32, url: Option<String>) -> El {
    row()
        .w_full()
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .center_y()
        .gap(spacing::SMALL)
        .fill(color(ink).alpha(0.10))
        .child(icon(s, glyph, 11.0).pixels_tint(color(ink)))
        .child(caption(message).font(CAPTION2).grow(1.0).min_w(0.0).truncate_middle())
        .children(url.map(|url| {
            button("project-git-open-pr", "Open").on_press_tx(move |s: &mut AppState, tx| {
                if let Err(error) = tx.open_url(&url) {
                    s.message = Some(format!("Could not open the pull request: {error}"));
                }
            })
        }))
}

fn subtab_button(
    s: &AppState,
    project_id: &str,
    key: &'static str,
    label: &'static str,
    glyph: &str,
    tab: SubTab,
    current: SubTab,
) -> El {
    let active = tab == current;
    let pid = project_id.to_owned();
    let tint = color(if active { dark::text::PRIMARY } else { dark::text::MUTED });
    col()
        .key(key)
        .label(label)
        .role("button")
        .focusable(true)
        .checked(active)
        .grow(1.0)
        .h_full()
        .px(spacing::SMALL + 2.0)
        .focus_border(color(dark::accent::OCEAN))
        .child(el().grow(1.0))
        .child(
            row()
                .w_full()
                .center()
                .gap(4.0)
                .child(icon(s, glyph, 11.0).pixels_tint(tint))
                .child(
                    caption(label)
                        .font(rune::TextStyle::new(theme::CAPTION.size, if active { 600.0 } else { 400.0 }).family(theme::BODY.family))
                        .color(tint),
                ),
        )
        .child(el().grow(1.0))
        .child(el().w_full().h(2.0).fill(if active { color(dark::accent::OCEAN) } else { rune::Color::TRANSPARENT }))
        .on_press(move |s: &mut AppState| {
            if tab != SubTab::Commits {
                leave(s, &pid);
            }
            if let Some(st) = s.project_git.get_mut(&pid) {
                st.subtab = tab;
            }
        })
}

// MARK: - Commits

const ROW_HEIGHT: f32 = 34.0;
const LANE_WIDTH: f32 = 15.0;
const GUTTER_LEADING: f32 = 10.0;
const STAT_COLUMN: f32 = 88.0;
const AUTHOR_COLUMN: f32 = 52.0;
const TIME_COLUMN: f32 = 44.0;
const SHA_COLUMN: f32 = 76.0;

fn gutter_width(lanes: i64) -> f32 {
    GUTTER_LEADING + lanes.clamp(1, 9) as f32 * LANE_WIDTH + 6.0
}

fn lane_centre(lane: i64) -> f32 {
    GUTTER_LEADING + lane as f32 * LANE_WIDTH + LANE_WIDTH / 2.0
}

/// Mac `GraphLanePainter`, with straight elbows: other lanes dim while one is highlighted.
fn lane_gutter(row: &GraphRow, commit: &GitCommit, width: f32, highlighted: Option<i64>, selected: bool) -> El {
    let mid = ROW_HEIGHT / 2.0;
    let ink = |index: i64, dim: f32| {
        let c = lane_color(index);
        if highlighted.is_some_and(|h| h != index) { c.alpha(dim) } else { c }
    };
    let mut gutter = el().w(width).h(ROW_HEIGHT).clip_rounded(0.0);
    for seg in &row.segments {
        let c = ink(seg.color_index, 0.32);
        let thick = if highlighted == Some(seg.color_index) { 2.2 } else { 1.6 };
        let (from, to) = (lane_centre(seg.from_lane), lane_centre(seg.to_lane));
        let (y, h, x) = match seg.kind {
            GraphSegmentKind::PassThrough => (0.0, ROW_HEIGHT, from),
            GraphSegmentKind::Incoming => (0.0, mid, from),
            GraphSegmentKind::Outgoing => (mid, mid, to),
        };
        gutter = gutter.child(el().size(thick, h).absolute(x - thick / 2.0, y).fill(c));
        if seg.kind != GraphSegmentKind::PassThrough && (to - from).abs() > 0.5 {
            gutter = gutter.child(el().size((to - from).abs(), thick).absolute(from.min(to), mid - thick / 2.0).fill(c));
        }
    }
    let tip = !commit.refs.is_empty();
    let merge = commit.parents.len() > 1;
    let radius = if tip { 5.0 } else if merge { 4.5 } else { 3.75 };
    let c = ink(row.color_index, 0.45);
    let x = lane_centre(row.lane);
    let circle = |r: f32| el().size(r * 2.0, r * 2.0).absolute(x - r, mid - r).radius(r);
    if tip {
        gutter = gutter.child(circle(radius + 3.0).border(2.0, c.alpha(0.28)));
    }
    if commit.parents.is_empty() {
        gutter = gutter.child(circle(radius + 2.2).border(1.0, c.alpha(0.5)));
    }
    // The canvas-coloured ring stands in for the Mac's halo cut-out around the dot.
    gutter = gutter.child(if merge {
        circle(radius).fill(color(dark::surfaces::CANVAS)).border(2.0, c)
    } else {
        circle(radius + 1.5).fill(c).border(1.5, color(dark::surfaces::CANVAS))
    });
    if selected {
        gutter = gutter.child(circle(radius + 4.2).border(1.5, color(dark::accent::OCEAN)));
    }
    gutter
}

#[derive(PartialEq)]
enum DateGroup {
    Today,
    Yesterday,
    ThisWeek,
    Month(i64, u32),
}

impl DateGroup {
    fn new(clock: &super::home::Clock, seconds: i64) -> Self {
        let day = clock.day(seconds);
        match clock.today() - day {
            0 => Self::Today,
            1 => Self::Yesterday,
            2..=6 => Self::ThisWeek,
            _ => {
                let (year, month, _) = civil(day);
                Self::Month(year, month)
            }
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Today => "Today".into(),
            Self::Yesterday => "Yesterday".into(),
            Self::ThisWeek => "Earlier This Week".into(),
            Self::Month(year, month) => format!("{} {year}", MONTHS[*month as usize - 1]),
        }
    }
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/// Days since 1970 to (year, month, day), Howard Hinnant's `civil_from_days`.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// "4 Dec 2026 at 19:18" in local time.
fn authored(clock: &super::home::Clock, seconds: i64) -> String {
    let local = clock.shift(seconds);
    let (year, month, day) = civil(local.div_euclid(86_400));
    let minutes = local.rem_euclid(86_400) / 60;
    format!("{day} {} {year} at {:02}:{:02}", &MONTHS[month as usize - 1][..3], minutes / 60, minutes % 60)
}

fn commits_view(s: &AppState, project: &flotilla_core::store::CoreProjectRecord, state: &ProjectGitState) -> El {
    let drag_pid = project.id.clone();
    let left = col()
        .key("project-git-commits")
        .w(state.split_width.clamp(460.0, 1100.0))
        .min_w(460.0)
        .h_full()
        .fill(color(dark::surfaces::CANVAS))
        .child(graph_top_bar(s, project, state))
        .child(hairline())
        .child(graph_body(s, project, state));

    let splitter = el()
        .key("project-git-splitter")
        .w(1.0)
        .h_full()
        .fill(color(dark::stroke::SUBTLE))
        .cursor(rune::Cursor::ResizeEw)
        .hover_fill(color(dark::accent::OCEAN).alpha(0.35))
        .on_drag(move |s: &mut AppState, drag, tx| {
            let Some(pg) = s.project_git.get_mut(&drag_pid) else { return };
            match drag.phase {
                Phase::Down => drag.data = pg.split_width,
                Phase::Move => {
                    pg.split_width = (drag.data + drag.dx).clamp(460.0, 1100.0);
                    tx.instant();
                }
                Phase::Up if drag.cancelled() => pg.split_width = drag.data,
                Phase::Up => {}
            }
        });

    row()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(left)
        .child(splitter)
        .child(detail_view(s, project, state))
}

fn graph_top_bar(s: &AppState, project: &flotilla_core::store::CoreProjectRecord, state: &ProjectGitState) -> El {
    let all_rows: HashMap<String, i64> = graph_rows(
        state.loaded_commits().iter().map(|c| GraphNode { sha: c.sha.clone(), parents: c.parents.clone() }).collect(),
    )
    .into_iter()
    .map(|r| (r.sha, r.color_index))
    .collect();
    let chip = |key: String, title: &str, lane: Option<rune::Color>, glyph: Option<&str>, current: bool, selected: bool, filter: Option<String>| {
        let ink = color(if selected { dark::accent::OCEAN } else { dark::text::SECONDARY });
        let pid = project.id.clone();
        let mut chip = row()
            .key(key)
            .label(title)
            .role("button")
            .focusable(true)
            .checked(selected)
            .center_y()
            .gap(4.0)
            .px(8.0)
            .py(3.5)
            .radius(10.0)
            .fill(if selected { color(dark::accent::OCEAN).alpha(0.16) } else { color(dark::surfaces::ELEVATED).alpha(0.6) })
            .hover_fill(color(dark::surfaces::ELEVATED))
            .focus_border(color(dark::accent::OCEAN))
            .help(if selected { format!("Showing only {title} — click to clear") } else { format!("Show only commits reachable from {title}") });
        if selected {
            chip = chip.border(1.0, color(dark::accent::OCEAN).alpha(0.55));
        }
        chip = match (lane, glyph) {
            (Some(lane), _) => chip.child(el().size(6.0, 6.0).radius(3.0).fill(lane)),
            (None, Some(glyph)) => chip.child(icon(s, glyph, 8.0).pixels_tint(ink)),
            _ => chip,
        };
        chip.child(caption(title).font(mono(10.0, if current { 600.0 } else { 500.0 })).color(ink))
            .children(current.then(|| icon(s, "navigation", 7.0).pixels_tint(ink)))
            .on_press(move |s: &mut AppState| {
                let first = {
                    let Some(st) = s.project_git.get_mut(&pid) else { return };
                    st.branch_filter = if st.branch_filter == filter { None } else { filter.clone() };
                    let first = st.filtered().first().map(|c| c.sha.clone());
                    first.filter(|_| st.selected_sha.as_ref().is_none_or(|sel| !st.filtered().iter().any(|c| &c.sha == sel)))
                };
                if let Some(sha) = first {
                    select_commit(s, &pid, &sha);
                }
            })
    };
    let mut chips = row()
        .center_y()
        .gap(5.0)
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .child(chip("project-git-branch-all".into(), "All branches", None, Some("layers"), false, state.branch_filter.is_none(), None));
    if !state.branches.is_empty() {
        chips = chips.child(el().w(1.0).h(14.0).mx(2.0).fill(color(dark::stroke::SUBTLE)));
    }
    for branch in &state.branches {
        let title = flotilla_core::domain::branch_display_name(branch.name.clone());
        chips = chips.child(chip(
            format!("project-git-branch-{}", branch.name),
            &title,
            all_rows.get(&branch.tip_sha).map(|&i| lane_color(i)),
            Some(if branch.is_remote { "cloud" } else { "git-branch" }),
            branch.is_current,
            state.branch_filter.as_ref() == Some(&branch.name),
            Some(branch.name.clone()),
        ));
    }

    let pid_search = project.id.clone();
    let pid_refresh = project.id.clone();
    let pid_seen = project.id.clone();
    let unseen = state.new_commits(s.settings.values.git.highlight_unseen_commits).len();
    row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .child(row().grow(1.0).min_w(0.0).scroll_x().child(chips))
        .child(
            row()
                .center_y()
                .gap(5.0)
                .w(200.0)
                .px(spacing::SMALL)
                .py(4.0)
                .radius(11.0)
                .fill(color(dark::surfaces::ELEVATED))
                .child(icon(s, "search", 11.0).pixels_tint(color(dark::text::MUTED)))
                .child(
                    text_input(&state.search, theme::CAPTION)
                        .placeholder("Search commits…", color(dark::text::MUTED))
                        .key("project-git-search")
                        .label("Search commits")
                        .single_line()
                        .grow(1.0)
                        .on_edit(move |s: &mut AppState| {
                            &mut s.project_git.get_mut(&pid_search).expect("project_git exists when editing search").search
                        }),
                ),
        )
        .children((unseen > 0).then(|| {
            row()
                .key("project-git-unseen")
                .label(&format!("{unseen} new"))
                .role("button")
                .focusable(true)
                .center_y()
                .gap(4.0)
                .px(7.0)
                .py(2.5)
                .radius(9.0)
                .fill(color(dark::accent::OCEAN).alpha(0.16))
                .help("Commits since you last opened this view — click to mark as seen")
                .child(el().size(5.0, 5.0).radius(2.5).fill(color(dark::accent::OCEAN)))
                .child(caption(format!("{unseen} new")).font(rune::TextStyle::new(10.0, 500.0).family(theme::BODY.family)).color(color(dark::accent::OCEAN)))
                .on_press(move |s: &mut AppState| mark_seen(s, &pid_seen))
        }))
        .child(
            button_content("project-git-refresh", "Refresh")
                .help("Rebuild the graph from disk")
                .fill(rune::Color::TRANSPARENT)
                .mr(spacing::MEDIUM)
                .child(icon(s, "rotate-cw", 12.0))
                .on_press(move |s: &mut AppState| refresh(s, &pid_refresh)),
        )
}

fn graph_body(s: &AppState, project: &flotilla_core::store::CoreProjectRecord, state: &ProjectGitState) -> El {
    let commits = match &state.commits {
        None => return col().grow(1.0).w_full().center().child(caption("Walking the commit graph…").color(color(dark::text::MUTED))),
        Some(Err(err)) => return unavailable(s, "alert-triangle", "Couldn’t Draw the Graph", err),
        Some(Ok(commits)) if commits.is_empty() => {
            return unavailable(s, "git-commit-horizontal", "No Commits", "This repository has no commit history yet.")
        }
        Some(Ok(_)) => state.filtered(),
    };
    if commits.is_empty() {
        return if state.search.text.trim().is_empty() {
            unavailable(
                s,
                "git-branch",
                "Nothing on This Branch",
                &format!("No commits in the loaded window are reachable from “{}”.", state.branch_filter.as_deref().unwrap_or_default()),
            )
        } else {
            let pid = project.id.clone();
            unavailable(s, "search", "No Matching Commits", &format!("No commits match “{}”.", state.search.text.trim())).child(
                button("project-git-clear-search", "Clear Search").on_press(move |s: &mut AppState| {
                    if let Some(st) = s.project_git.get_mut(&pid) {
                        st.search = TextEdit::new("");
                    }
                }),
            )
        };
    }

    let rows: Vec<GraphRow> = graph_rows(commits.iter().map(|c| GraphNode { sha: c.sha.clone(), parents: c.parents.clone() }).collect());
    let lanes = rows.iter().map(|r| r.lane_count).max().unwrap_or(1);
    let gutter = gutter_width(lanes);
    let highlighted = state.selected_sha.as_ref().and_then(|sha| rows.iter().find(|r| &r.sha == sha)).map(|r| r.color_index);
    let new = state.new_commits(s.settings.values.git.highlight_unseen_commits);
    let first_seen = (!new.is_empty()).then(|| commits.iter().find(|c| !new.contains(&c.sha)).map(|c| c.sha.clone())).flatten();
    let clock = s.home.clock();

    let header = row()
        .w_full()
        .py(5.0)
        .center_y()
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE))
        .child(el().w(gutter))
        .child(
            row()
                .grow(1.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .child(caps("Commit"))
                .child(el().grow(1.0))
                .child(row().w(STAT_COLUMN).justify_end().child(caps("Changes")))
                .child(row().w(AUTHOR_COLUMN).child(caps("By")))
                .child(row().w(TIME_COLUMN).justify_end().child(caps("When")))
                .child(row().w(SHA_COLUMN).justify_end().child(caps("ID"))),
        );

    let mut list = col()
        .key("project-git-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .on_key(|s: &mut AppState, event, tx| {
            let offset = match event.key {
                rune::Key::Up => -1,
                rune::Key::Down => 1,
                _ => return false,
            };
            let Some(project_id) = s.active_project().map(|p| p.id.clone()) else { return false };
            let Some(st) = s.project_git.get(&project_id) else { return false };
            let filtered = st.filtered();
            let index = st.selected_sha.as_ref().and_then(|sha| filtered.iter().position(|c| &c.sha == sha));
            let target = match index {
                None => filtered.first(),
                Some(i) => filtered.get((i as i64 + offset).max(0) as usize),
            };
            let Some(commit) = target.map(|c| (c.sha.clone(), c.short_sha.clone())) else { return true };
            select_commit(s, &project_id, &commit.0);
            let key = format!("project-git-row-{}", commit.1);
            tx.focus(&key, true);
            tx.scroll_into_view(key);
            true
        });

    let mut index = 0;
    while index < commits.len() {
        let group = DateGroup::new(clock, commits[index].author_date as i64);
        let end = commits[index..].iter().position(|c| DateGroup::new(clock, c.author_date as i64) != group).map_or(commits.len(), |n| index + n);
        list = list.child(
            row()
                .w_full()
                .px(10.0)
                .py(4.0)
                .center_y()
                .sticky_top(0.0)
                .fill(color(dark::surfaces::PANEL))
                .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE).alpha(0.4))
                .child(caps(&group.title()).grow(1.0))
                .child(caption((end - index).to_string()).font(mono(10.0, 400.0)).color(color(dark::text::MUTED))),
        );
        for (commit, graph) in commits[index..end].iter().zip(&rows[index..end]) {
            if first_seen.as_ref() == Some(&commit.sha) {
                list = list.child(
                    row()
                        .key("project-git-seen-separator")
                        .label("Everything below was already seen")
                        .w_full()
                        .px(10.0)
                        .py(spacing::SMALL)
                        .center_y()
                        .gap(spacing::SMALL)
                        .child(el().grow(1.0).h(1.0).fill(color(dark::accent::OCEAN).alpha(0.35)))
                        .child(caption("Seen before").font(CAPTION2).color(color(dark::text::MUTED)))
                        .child(el().grow(1.0).h(1.0).fill(color(dark::stroke::SUBTLE))),
                );
            }
            list = list.child(commit_row(s, project, state, commit, graph, gutter, highlighted, new.contains(&commit.sha)));
        }
        index = end;
    }

    let legend = |shape: El, label: &str| row().center_y().gap(5.0).child(el().size(12.0, 12.0).center().child(shape)).child(caption(label).font(CAPTION2).color(color(dark::text::MUTED)));
    let muted = color(dark::text::MUTED);
    let summary = format!(
        "{} {} · {lanes} {} · {} branches",
        commits.len(),
        if commits.len() == 1 { "commit" } else { "commits" },
        if lanes == 1 { "lane" } else { "lanes" },
        state.branches.len()
    );
    let footer = row()
        .w_full()
        .px(spacing::MEDIUM)
        .py(5.0)
        .center_y()
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([borders::THIN, 0.0, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .child(legend(el().size(12.0, 12.0).center().radius(6.0).border(1.5, muted.alpha(0.35)).child(el().size(7.0, 7.0).radius(3.5).fill(muted)), "Branch tip"))
        .child(legend(el().size(8.0, 8.0).radius(4.0).border(1.6, muted), "Merge"))
        .child(legend(el().size(11.0, 11.0).center().radius(5.5).border(1.0, muted.alpha(0.5)).child(el().size(6.0, 6.0).radius(3.0).fill(muted)), "Root"))
        .child(el().grow(1.0))
        .child(caption(summary).key("project-git-summary").font(CAPTION2).color(muted));

    col().w_full().grow(1.0).min_h(0.0).child(header).child(list).child(footer)
}

#[allow(clippy::too_many_arguments)]
fn commit_row(
    s: &AppState,
    project: &flotilla_core::store::CoreProjectRecord,
    state: &ProjectGitState,
    commit: &GitCommit,
    graph: &GraphRow,
    gutter: f32,
    highlighted: Option<i64>,
    is_new: bool,
) -> El {
    let selected = state.selected_sha.as_deref() == Some(&commit.sha);
    let muted = color(dark::text::MUTED);
    let accent = color(dark::accent::OCEAN);
    let mut content = row()
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .child(
            text(&commit.subject)
                .font(rune::TextStyle::new(theme::BODY.size, if selected { 500.0 } else { 400.0 }).family(theme::BODY.family))
                .color(color(if selected { dark::text::PRIMARY } else { dark::text::SECONDARY }))
                .min_w(0.0)
                .truncate(),
        );
    if is_new {
        content = content.child(ref_chip(s, "NEW", "sparkles", accent, None));
    }
    if state.unpushed.contains(&commit.sha) {
        content = content.child(ref_chip(s, "unpushed", "circle-arrow-up", accent, None));
    }
    if let Some(first) = commit.refs.first() {
        content = content.child(commit_ref_chip(s, first, Some(112.0)));
    }
    if commit.refs.len() > 1 {
        let rest: Vec<&str> = commit.refs[1..].iter().map(|r| r.name.as_str()).collect();
        content = content.child(ref_chip(s, &format!("+{}", rest.len()), "hash", muted, None).help(rest.join("\n")));
    }
    let stat = &commit.stat;
    let stat_cell = if stat.additions == 0 && stat.deletions == 0 {
        row().child(caption("—").font(mono(10.0, 400.0)).color(muted.alpha(0.6)))
    } else {
        row()
            .gap(3.5)
            .child(caption(format!("+{}", stat.additions)).font(mono(10.0, 500.0)).color(color(dark::diff::ADDED)))
            .child(caption(format!("−{}", stat.deletions)).font(mono(10.0, 500.0)).color(color(dark::diff::REMOVED)))
    };
    let mut author = row()
        .w(AUTHOR_COLUMN)
        .center_y()
        .gap(3.5)
        .child(identity_mark(&commit.author_name, &commit.author_email, 18.0).help(format!("{} <{}>", commit.author_name, commit.author_email)));
    if let Some(attribution) = state.attributions.get(&commit.sha) {
        author = author
            .child(caption("+").font(rune::TextStyle::new(7.0, 700.0).family(theme::BODY.family)).color(muted.alpha(0.6)))
            .child(logo(s, attribution.agent, 16.0).help(format!(
                "{}{} — {}",
                attribution.agent.display_name(),
                attribution.session_title.as_ref().map(|t| format!(" · {t}")).unwrap_or_default(),
                attribution.explanation
            )));
    }
    let web = state.remote.as_deref().and_then(|remote| web_url(remote, &commit.sha));
    content = content
        .child(el().grow(1.0).min_w(spacing::SMALL))
        .child(row().w(STAT_COLUMN).justify_end().child(stat_cell))
        .child(author)
        .child(row().w(TIME_COLUMN).justify_end().child(caption(super::home::widgets::compact_age(commit.author_date as i64)).font(CAPTION2).color(muted)))
        .child(
            row()
                .w(SHA_COLUMN)
                .justify_end()
                .center_y()
                .gap(4.0)
                .child(caption(&commit.short_sha).font(mono(10.0, 400.0)).color(muted))
                .children(web.map(|url| {
                    button_content(format!("project-git-row-web-{}", commit.short_sha), "Open commit on the web")
                        .padding(0.0)
                        .fill(rune::Color::TRANSPARENT)
                        .child(icon(s, "arrow-up-right", 10.0).pixels_tint(muted))
                        .on_press_tx(move |s: &mut AppState, tx| {
                            if let Err(error) = tx.open_url(&url) {
                                s.message = Some(format!("Could not open the commit: {error}"));
                            }
                        })
                })),
        );
    let (sha, pid) = (commit.sha.clone(), project.id.clone());
    let mut line = row()
        .key(format!("project-git-row-{}", commit.short_sha))
        .label(&commit.subject)
        .role("button")
        .focusable(true)
        .checked(selected)
        .w_full()
        .h(ROW_HEIGHT)
        .center_y()
        .fill(if selected { accent.alpha(0.10) } else { rune::Color::TRANSPARENT })
        .hover_fill(if selected { accent.alpha(0.10) } else { color(dark::text::PRIMARY).alpha(0.05) })
        .child(lane_gutter(graph, commit, gutter, highlighted, selected))
        .child(content)
        .on_press(move |s: &mut AppState| select_commit(s, &pid, &sha));
    if selected {
        line = line.child(el().size(2.0, ROW_HEIGHT).absolute(0.0, 0.0).fill(accent));
    }
    line
}

// MARK: - Commit detail

fn detail_view(s: &AppState, project: &flotilla_core::store::CoreProjectRecord, state: &ProjectGitState) -> El {
    let shell = || col().key("project-git-detail").grow(1.0).min_w(360.0).h_full().fill(color(dark::surfaces::CANVAS));
    let detail = state.detail.as_ref().filter(|(sha, _)| state.selected_sha.as_ref() == Some(sha));
    let commit = match detail {
        Some((_, Ok(detail))) => Some(&detail.commit),
        _ => state
            .selected_sha
            .as_ref()
            .and_then(|sha| state.loaded_commits().iter().find(|c| &c.sha == sha)),
    };
    let Some(commit) = commit else {
        return shell().child(if state.detail_rx.is_some() {
            col().grow(1.0).w_full().center().child(caption("Loading…"))
        } else {
            unavailable(s, "circle-dashed", "No Commit Selected", "Pick a commit from the timeline to inspect it.")
        });
    };
    let clock = s.home.clock();
    let muted = color(dark::text::MUTED);
    let accent = color(dark::accent::OCEAN);

    // Header
    let sha_full = commit.sha.clone();
    let mut sha_row = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .child(
            caption(&commit.short_sha)
                .font(mono(11.0, 400.0))
                .px(6.0)
                .py(2.0)
                .radius(radii::SMALL)
                .fill(color(dark::surfaces::ELEVATED)),
        )
        .child(
            button_content("project-git-copy-sha", "Copy the full SHA")
                .help("Copy the full SHA")
                .padding(2.0)
                .fill(rune::Color::TRANSPARENT)
                .child(icon(s, "copy", 12.0).pixels_tint(muted))
                .on_press_tx(move |s: &mut AppState, tx| {
                    tx.copy(sha_full.clone());
                    s.message = Some("Copied the commit SHA.".into());
                }),
        );
    let web = state.remote.as_deref().and_then(|remote| web_url(remote, &commit.sha));
    if let Some(url) = web.clone() {
        sha_row = sha_row.child(
            button_content("project-git-web", "Open on the Web")
                .fill(rune::Color::TRANSPARENT)
                .padding(2.0)
                .child(icon(s, "arrow-up-right", 11.0).pixels_tint(color(dark::text::INTERACTIVE)))
                .child(caption("Open on the Web").font(CAPTION2).color(color(dark::text::INTERACTIVE)))
                .on_press_tx(move |s: &mut AppState, tx| {
                    if let Err(error) = tx.open_url(&url) {
                        s.message = Some(format!("Could not open the commit: {error}"));
                    }
                }),
        );
    }
    sha_row = sha_row.child(el().grow(1.0));
    if state.unpushed.contains(&commit.sha) {
        sha_row = sha_row.child(ref_chip(s, "not pushed", "circle-arrow-up", accent, None));
    }
    let header = col()
        .w_full()
        .padding(spacing::LARGE)
        .gap(spacing::SMALL)
        .child(text(&commit.subject).font(rune::TextStyle::new(15.0, 600.0).family(theme::BODY.family)).w_full().wrap())
        .children((!commit.body.trim().is_empty()).then(|| caption(commit.body.trim()).font(rune::TextStyle::new(12.0, 400.0).family(theme::BODY.family)).w_full().wrap()))
        .child(sha_row);

    // Identity
    let attribution = state.attributions.get(&commit.sha);
    let mut who = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(text(&commit.author_name).font(rune::TextStyle::new(12.0, 500.0).family(theme::BODY.family)))
        .child(caption(&commit.author_email).font(CAPTION2).color(muted))
        .child(caption(format!("authored {}", authored(clock, commit.author_date as i64))).font(CAPTION2));
    if let Some(a) = attribution {
        let label: Vec<&str> = [Some(a.agent.display_name()), a.model.as_deref(), a.session_title.as_deref()].into_iter().flatten().collect();
        who = who.child(
            row()
                .key("project-git-attribution")
                .center_y()
                .gap(4.0)
                .pt(1.0)
                .child(logo(s, a.agent, 12.0))
                .child(caption(label.join(" · ")).font(CAPTION2).color(accent).truncate())
                .child(caption(a.explanation).font(CAPTION2).color(muted)),
        );
    }
    if commit.committer_name != commit.author_name || commit.committer_email != commit.author_email {
        who = who.child(caption(format!("committed by {} · {}", commit.committer_name, authored(clock, commit.committer_date as i64))).font(CAPTION2).color(muted));
    }
    let mut identity = col()
        .w_full()
        .px(spacing::LARGE)
        .py(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .child(row().w_full().gap(spacing::SMALL).child(identity_mark(&commit.author_name, &commit.author_email, 28.0)).child(who));
    if let Some(goal) = attribution.and_then(|a| a.prompt.as_deref()).filter(|g| !g.trim().is_empty()) {
        identity = identity.child(
            col()
                .key("project-git-agent-goal")
                .w_full()
                .gap(4.0)
                .child(caption("Initial Goal / Prompt").font(rune::TextStyle::new(10.0, 500.0).family(theme::BODY.family)))
                .child(
                    caption(goal.trim())
                        .color(color(dark::text::PRIMARY))
                        .w_full()
                        .wrap()
                        .px(spacing::SMALL)
                        .py(6.0)
                        .radius(radii::SMALL)
                        .fill(color(dark::surfaces::ELEVATED))
                        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE)),
                ),
        );
    }
    if !commit.refs.is_empty() {
        identity = identity.child(row().w_full().gap(spacing::X_SMALL).children(commit.refs.iter().map(|r| commit_ref_chip(s, r, None))));
    }
    if !commit.parents.is_empty() {
        let mut parents = row()
            .center_y()
            .gap(spacing::X_SMALL)
            .child(caption(if commit.parents.len() > 1 { "parents" } else { "parent" }).font(CAPTION2).color(muted));
        for parent in &commit.parents {
            let loaded = state.loaded_commits().iter().any(|c| &c.sha == parent);
            let short: String = parent.chars().take(7).collect();
            let (pid, sha) = (project.id.clone(), parent.clone());
            parents = parents.child(
                button_content(format!("project-git-parent-{short}"), &format!("Parent {short}"))
                    .help(if loaded { "Jump to this parent" } else { "This parent isn't in the loaded history yet" })
                    .disabled(!loaded)
                    .px(5.0)
                    .py(1.5)
                    .radius(8.0)
                    .child(caption(&short).font(mono(10.0, 400.0)).color(color(if loaded { dark::text::SECONDARY } else { dark::text::MUTED })))
                    .on_press(move |s: &mut AppState| select_commit(s, &pid, &sha)),
            );
        }
        identity = identity.child(parents);
    }

    // Agent actions
    let files = match detail {
        Some((_, Ok(detail))) => Some(&detail.files),
        _ => None,
    };
    let stat = files.map_or(commit.stat.clone(), |files| {
        files.iter().fold(GitDiffStat::default(), |mut total, f| {
            let s = file_stat(&f.hunks);
            total.additions += s.additions;
            total.deletions += s.deletions;
            total
        })
    });
    let repo_name = Path::new(&state.scope_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let changes_line = (stat.additions + stat.deletions > 0).then(|| format!("\n\nChanges: +{} -{}", stat.additions, stat.deletions)).unwrap_or_default();
    let body_section = |heading: &str| (!commit.body.is_empty()).then(|| format!("\n\n{heading}:\n{}", commit.body)).unwrap_or_default();
    let explain = format!(
        "Please explain commit {} (\"{}\") in repository {repo_name}.{}{changes_line}\n\nBreak down why these changes were made, highlight key logic modifications, and point out any potential edge cases or side effects.",
        commit.short_sha, commit.subject, body_section("Commit message")
    );
    let changelog = format!(
        "Please draft a concise, user-facing changelog entry / release note for commit {} (\"{}\") in repository {repo_name}.{}{changes_line}\n\nFormat the release note with a bullet summary suitable for a product changelog under standard sections (e.g. Added, Fixed, Changed).",
        commit.short_sha, commit.subject, body_section("Commit details")
    );
    let note = release_note(commit, web.as_deref(), &stat);
    let action = |key: &str, label: &str, glyph: &str, trailing: &str, ink: rune::Color| {
        button_content(key.to_owned(), label)
            .grow(1.0)
            .px(10.0)
            .py(7.0)
            .gap(6.0)
            .radius(radii::SMALL)
            .fill(ink.alpha(0.08))
            .hover_fill(ink.alpha(0.14))
            .border(borders::HAIRLINE, ink.alpha(0.22))
            .child(icon(s, glyph, 11.0).pixels_tint(ink))
            .child(caption(label).font(rune::TextStyle::new(theme::CAPTION.size, 500.0).family(theme::BODY.family)).color(color(dark::text::PRIMARY)))
            .child(el().grow(1.0))
            .child(icon(s, trailing, 8.0).pixels_tint(ink))
    };
    let pid_menu = project.id.clone();
    let mut actions = col().w_full().px(spacing::LARGE).py(spacing::SMALL + 2.0).gap(spacing::SMALL).child(
        row()
            .w_full()
            .gap(spacing::SMALL)
            .child(
                action("project-git-explain", "Explain with Agent", "sparkles", "arrow-up-right", accent)
                    .help("Open a new agent session to explain this commit")
                    .on_press_tx(move |s: &mut AppState, tx| s.open_create_with_goal(&explain, tx)),
            )
            .child(
                action("project-git-changelog", "Generate Changelog", "notebook-text", "chevron-down", color(dark::status::REVIEW))
                    .checked(state.changelog_menu)
                    .help("Copy markdown release notes or draft changelog with an agent")
                    .on_press(move |s: &mut AppState| {
                        if let Some(st) = s.project_git.get_mut(&pid_menu) {
                            st.changelog_menu = !st.changelog_menu;
                        }
                    }),
            ),
    );
    if state.changelog_menu {
        let (pid_a, pid_b) = (project.id.clone(), project.id.clone());
        actions = actions.child(
            row()
                .key("project-git-changelog-menu")
                .w_full()
                .justify_end()
                .gap(spacing::SMALL)
                .child(
                    button_content("project-git-changelog-copy", "Copy Markdown Snippet")
                        .child(icon(s, "copy", 11.0))
                        .child(caption("Copy Markdown Snippet"))
                        .on_press_tx(move |s: &mut AppState, tx| {
                            tx.copy(note.clone());
                            if let Some(st) = s.project_git.get_mut(&pid_a) {
                                st.changelog_menu = false;
                            }
                            s.message = Some("Copied the release note.".into());
                        }),
                )
                .child(
                    button_content("project-git-changelog-agent", "Draft Notes with Agent…")
                        .child(icon(s, "sparkles", 11.0))
                        .child(caption("Draft Notes with Agent…"))
                        .on_press_tx(move |s: &mut AppState, tx| {
                            if let Some(st) = s.project_git.get_mut(&pid_b) {
                                st.changelog_menu = false;
                            }
                            s.open_create_with_goal(&changelog, tx);
                        }),
                ),
        );
    }

    // Stat summary
    let count = files.map_or(commit.changed_file_count as usize, Vec::len);
    let mut summary = col().w_full().px(spacing::LARGE).py(spacing::MEDIUM).gap(spacing::SMALL).child(
        row()
            .w_full()
            .center_y()
            .child(caption(format!("{count} file{} changed", if count == 1 { "" } else { "s" })).font(rune::TextStyle::new(theme::CAPTION.size, 500.0).family(theme::BODY.family)).grow(1.0))
            .child(stat_chips(&stat)),
    );
    if stat.additions + stat.deletions > 0 {
        summary = summary.child(
            row()
                .w_full()
                .h(4.0)
                .gap(1.0)
                .children((stat.additions > 0).then(|| el().grow(stat.additions as f32).h_full().radius(2.0).fill(color(dark::diff::ADDED))))
                .children((stat.deletions > 0).then(|| el().grow(stat.deletions as f32).h_full().radius(2.0).fill(color(dark::diff::REMOVED)))),
        );
    }

    // Files
    let mut file_list = col().w_full();
    match (files, detail) {
        (Some(files), _) if !files.is_empty() => {
            for file in files {
                let key = format!("commit:{}", file.path);
                let expanded = state.expanded.contains(&key);
                let pid = project.id.clone();
                let mut entry = col().w_full().child(
                    row()
                        .key(format!("project-git-detail-file-{}", file.path))
                        .label(&file.path)
                        .role("button")
                        .focusable(true)
                        .checked(expanded)
                        .w_full()
                        .px(spacing::LARGE)
                        .py(spacing::SMALL)
                        .gap(spacing::SMALL)
                        .center_y()
                        .hover_fill(color(dark::text::PRIMARY).alpha(0.05))
                        .child(icon(s, if expanded { "chevron-down" } else { "chevron-right" }, 9.0).pixels_tint(muted))
                        .child(kind_badge(file.kind, 16.0))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(caption(&file.path).font(mono(11.0, 400.0)).color(color(dark::text::PRIMARY)).truncate_middle())
                                .children(file.previous_path.as_ref().map(|was| caption(format!("was {was}")).font(mono(9.0, 400.0)).color(muted).truncate_middle())),
                        )
                        .child(stat_chips(&file_stat(&file.hunks)))
                        .on_press(move |s: &mut AppState| {
                            if let Some(st) = s.project_git.get_mut(&pid) {
                                if !st.expanded.remove(&key) {
                                    st.expanded.insert(key.clone());
                                }
                            }
                        }),
                );
                if expanded {
                    entry = entry.child(if file.hunks.is_empty() {
                        caption(match file.kind {
                            GitFileChangeKind::Renamed | GitFileChangeKind::Copied => "No content changes — the file only moved.",
                            _ => "No textual diff (this may be a binary file).",
                        })
                        .font(CAPTION2)
                        .color(muted)
                        .px(spacing::LARGE)
                        .pb(spacing::SMALL)
                    } else {
                        hunks_view(&file.hunks)
                    });
                }
                file_list = file_list.child(entry).child(hairline().opacity(0.5));
            }
        }
        (_, Some((_, Err(err)))) => file_list = file_list.child(caption(format!("Couldn't load commit: {err}")).padding(spacing::LARGE).wrap()),
        (None, _) => file_list = file_list.child(caption("Loading changes…").color(muted).padding(spacing::LARGE)),
        _ => {
            file_list = file_list.child(
                caption(if commit.parents.len() > 1 {
                    "This is a merge commit. Its changes belong to the commits it brings in."
                } else {
                    "This commit touched no files."
                })
                .color(muted)
                .padding(spacing::LARGE)
                .wrap(),
            )
        }
    }

    shell().child(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(rune::ScrollSpec::default())
            .child(header)
            .child(hairline())
            .child(identity)
            .child(hairline())
            .child(actions)
            .child(hairline())
            .child(summary)
            .child(hairline())
            .child(file_list),
    )
}

/// Mac `copyReleaseNote`.
fn release_note(commit: &GitCommit, web: Option<&str>, stat: &GitDiffStat) -> String {
    let link = web.map_or(format!("`{}`", commit.short_sha), |url| format!("[{}]({url})", commit.short_sha));
    let mut note = format!("- **{}** ({link} by @{})", commit.subject, commit.author_name);
    let trailer = |line: &str| {
        line.split_once(':').is_some_and(|(key, _)| {
            let key = key.to_lowercase();
            key.starts_with("flotilla-") || key == "co-authored-by" || key == "signed-off-by"
        })
    };
    let body: Vec<&str> = commit.body.lines().map(str::trim).filter(|l| !l.is_empty() && !trailer(l)).collect();
    if !body.is_empty() {
        note += &format!("\n  - {}", body.join(" "));
    } else if stat.additions + stat.deletions > 0 {
        note += &format!("\n  - Changes: +{} -{}", stat.additions, stat.deletions);
    }
    note
}

// MARK: - Changes

fn porcelain_kind(marker: &str) -> Option<GitFileChangeKind> {
    use GitFileChangeKind::*;
    Some(match marker.chars().next()? {
        'A' | '?' => Added,
        'M' => Modified,
        'D' => Deleted,
        'R' => Renamed,
        'C' => Copied,
        'T' => TypeChanged,
        'U' => Unmerged,
        _ => return None,
    })
}

fn change_kind(snapshot: &GitChangesSnapshot, diff: &FileDiff) -> GitFileChangeKind {
    let Some(entry) = snapshot.status.iter().find(|e| e.path == diff.path) else {
        return GitFileChangeKind::Modified;
    };
    if entry.is_untracked() {
        return GitFileChangeKind::Added;
    }
    let (first, second) = match diff.stage {
        DiffStage::Staged => (&entry.index_status, &entry.worktree_status),
        _ => (&entry.worktree_status, &entry.index_status),
    };
    porcelain_kind(first).or_else(|| porcelain_kind(second)).unwrap_or(GitFileChangeKind::Modified)
}

fn changes_view(s: &AppState, project: &flotilla_core::store::CoreProjectRecord, state: &ProjectGitState) -> El {
    let pid = project.id.clone();
    let pending = state.action_rx.is_some();
    let snapshot = state.changes.as_ref().and_then(|r| r.as_ref().ok());
    let all: Vec<&FileDiff> = snapshot.map(|c| c.staged.iter().chain(&c.unstaged).chain(&c.untracked).collect()).unwrap_or_default();
    let total = all.iter().fold(GitDiffStat::default(), |mut t, d| {
        let s = file_stat(&d.hunks);
        t.additions += s.additions;
        t.deletions += s.deletions;
        t
    });

    let toolbar_button = |key: &str, label: &str, glyph: &str| {
        button_content(key.to_owned(), label)
            .disabled(pending)
            .px(spacing::SMALL)
            .py(3.0)
            .radius(10.0)
            .child(icon(s, glyph, 11.0))
            .child(caption(label).font(rune::TextStyle::new(10.0, 500.0).family(theme::BODY.family)))
    };
    let branch = state.branch.clone().unwrap_or_else(|| "HEAD".into());
    let (push_branch, pr_branch, pid_push, pid_pr, pid_refresh) = (branch.clone(), branch, pid.clone(), pid.clone(), pid.clone());
    let toolbar = row()
        .w_full()
        .min_h(28.0)
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .center_y()
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE))
        .child(
            caption(match all.len() {
                0 => "Working tree clean".to_owned(),
                n => format!("{n} changed file{}", if n == 1 { "" } else { "s" }),
            })
            .key("project-git-changes-summary")
            .font(rune::TextStyle::new(theme::CAPTION.size, 500.0).family(theme::BODY.family)),
        )
        .child(stat_chips(&total))
        .child(el().grow(1.0))
        .child(toolbar_button("project-git-push", "Push", "circle-arrow-up").on_press(move |s: &mut AppState| {
            let branch = push_branch.clone();
            run_git_action(s, &pid_push, move |git, path| git.push(branch, path.to_owned()).map(|()| Some("Pushed branch.".into())).map_err(|e| e.to_string()), false);
        }))
        .child(
            toolbar_button("project-git-create-pr", "Create PR", "git-pull-request")
                .help("Push this branch and open a pull request from its commits")
                .on_press(move |s: &mut AppState| {
                    let branch = pr_branch.clone();
                    run_git_action(
                        s,
                        &pid_pr,
                        move |git, path| {
                            git.push(branch, path.to_owned()).map_err(|e| e.to_string())?;
                            flotilla_core::project::issues::create_pull_request(path)
                                .map(|url| Some(format!("Pull request opened — {url}")))
                                .map_err(|e| e.to_string())
                        },
                        false,
                    );
                }),
        )
        .child(
            button_content("project-git-refresh", "Refresh")
                .fill(rune::Color::TRANSPARENT)
                .child(icon(s, "rotate-cw", 11.0))
                .on_press(move |s: &mut AppState| refresh(s, &pid_refresh)),
        );

    let list = match (&state.changes, snapshot) {
        (None, _) => col().grow(1.0).w_full().center().child(caption("Loading changes…")),
        (Some(Err(err)), _) => unavailable(s, "alert-triangle", "Error Loading Changes", err),
        (_, Some(_)) if all.is_empty() => unavailable(s, "circle-check", "No Changes", "Working tree is clean.").key("project-git-empty"),
        (_, Some(snapshot)) => {
            let mut scroll = col().w_full().grow(1.0).min_h(0.0).pb(spacing::MEDIUM).scroll(rune::ScrollSpec::default());
            for (stage, title, glyph, entries, bulk) in [
                ("staged", "Staged", "layers", &snapshot.staged, "Unstage All"),
                ("unstaged", "Changes", "pencil", &snapshot.unstaged, "Stage All"),
                ("untracked", "Untracked", "sparkles", &snapshot.untracked, "Stage All"),
            ] {
                if entries.is_empty() {
                    continue;
                }
                scroll = scroll.child(section_header(s, &pid, state, stage, title, glyph, entries, bulk, pending));
                if state.collapsed_sections.contains(stage) {
                    continue;
                }
                for entry in entries {
                    scroll = scroll.child(change_row(s, &pid, state, snapshot, stage, entry, pending));
                }
            }
            scroll
        }
        _ => col(),
    };

    let staged = snapshot.map_or(0, |c| c.staged.len());
    let can_commit = staged > 0 && !state.commit_message.text.trim().is_empty() && !pending;
    let (pid_msg, pid_commit, pid_submit) = (pid.clone(), pid.clone(), pid.clone());
    let footer = col()
        .w_full()
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([borders::THIN, 0.0, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .child(
            caption(if staged == 0 { "Stage files to commit".to_owned() } else { format!("{staged} file{} staged", if staged == 1 { "" } else { "s" }) })
                .key("project-git-commit-hint")
                .font(CAPTION2)
                .color(color(dark::text::MUTED)),
        )
        .child(
            row()
                .w_full()
                .gap(spacing::SMALL)
                .center_y()
                .child(
                    text_input(&state.commit_message, theme::BODY)
                        .placeholder("Commit message", color(dark::text::MUTED))
                        .key("project-git-commit-message")
                        .label("Commit message")
                        .single_line()
                        .grow(1.0)
                        .px(spacing::SMALL)
                        .py(6.0)
                        .fill(color(dark::surfaces::ELEVATED))
                        .radius(radii::SMALL)
                        .border(borders::THIN, color(dark::stroke::SUBTLE))
                        .focus_border(color(dark::accent::OCEAN))
                        .on_edit(move |s: &mut AppState| {
                            &mut s.project_git.get_mut(&pid_msg).expect("project_git exists when editing commit message").commit_message
                        })
                        .on_submit(move |s: &mut AppState, _| commit(s, &pid_submit)),
                )
                .child(
                    button_content("project-git-commit", "Commit")
                        .disabled(!can_commit)
                        .focusable(can_commit)
                        .px(spacing::MEDIUM)
                        .py(5.0)
                        .fill(if can_commit { color(dark::accent::OCEAN) } else { color(dark::accent::OCEAN).alpha(0.35) })
                        .child(caption("Commit").color(rune::Color::WHITE))
                        .on_press(move |s: &mut AppState| commit(s, &pid_commit)),
                ),
        );

    col().grow(1.0).min_h(0.0).w_full().child(toolbar).child(list).child(footer)
}

fn commit(s: &mut AppState, project_id: &str) {
    let Some(state) = s.project_git.get(project_id) else { return };
    let message = state.commit_message.text.trim().to_owned();
    let staged = state.changes.as_ref().and_then(|r| r.as_ref().ok()).is_some_and(|c| !c.staged.is_empty());
    if message.is_empty() || !staged || state.action_rx.is_some() {
        return;
    }
    // Only a session's own worktree names one session: the main checkout can host several, or none.
    let scope = state.scope_path.clone();
    let session = s
        .sessions
        .iter()
        .find(|session| session.worktree.as_ref().is_some_and(|w| w.worktree_path == scope))
        .map(|session| session.id.clone());
    let env = s.commit_environment(session.as_deref());
    run_git_action(
        s,
        project_id,
        move |git, repo| git.commit(message, repo.to_owned(), env).map(|()| Some("Committed staged changes.".into())).map_err(|e| e.to_string()),
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn section_header(
    s: &AppState,
    pid: &str,
    state: &ProjectGitState,
    stage: &'static str,
    title: &str,
    glyph: &str,
    entries: &[FileDiff],
    bulk: &'static str,
    pending: bool,
) -> El {
    let collapsed = state.collapsed_sections.contains(stage);
    let muted = color(dark::text::MUTED);
    let paths: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
    let (pid_toggle, pid_bulk) = (pid.to_owned(), pid.to_owned());
    row()
        .key(format!("project-git-section-{stage}"))
        .label(title)
        .role("button")
        .focusable(true)
        .checked(!collapsed)
        .w_full()
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .center_y()
        .gap(spacing::SMALL)
        .sticky_top(0.0)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
        .child(icon(s, if collapsed { "chevron-right" } else { "chevron-down" }, 9.0).pixels_tint(muted))
        .child(icon(s, glyph, 10.0).pixels_tint(muted))
        .child(caption(title.to_uppercase()).font(rune::TextStyle::new(10.0, 600.0).tracking(0.6).family(theme::BODY.family)))
        .child(
            caption(entries.len().to_string())
                .font(mono(10.0, 600.0))
                .color(muted)
                .px(5.0)
                .py(1.0)
                .radius(8.0)
                .fill(color(dark::surfaces::ELEVATED)),
        )
        .child(el().grow(1.0))
        .child(
            button_content(format!("project-git-bulk-{stage}"), bulk)
                .disabled(pending)
                .fill(rune::Color::TRANSPARENT)
                .padding(0.0)
                .child(caption(bulk).font(rune::TextStyle::new(10.0, 500.0).family(theme::BODY.family)).color(color(dark::accent::OCEAN)))
                .on_press(move |s: &mut AppState| {
                    let paths = paths.clone();
                    run_git_action(
                        s,
                        &pid_bulk,
                        move |git, repo| {
                            if stage == "staged" { git.unstage(paths, repo.to_owned()) } else { git.stage(paths, repo.to_owned()) }
                                .map(|()| None)
                                .map_err(|e| e.to_string())
                        },
                        false,
                    );
                }),
        )
        .on_press(move |s: &mut AppState| {
            if let Some(st) = s.project_git.get_mut(&pid_toggle) {
                if !st.collapsed_sections.remove(stage) {
                    st.collapsed_sections.insert(stage);
                }
            }
        })
}

fn change_row(
    s: &AppState,
    pid: &str,
    state: &ProjectGitState,
    snapshot: &GitChangesSnapshot,
    stage: &'static str,
    entry: &FileDiff,
    pending: bool,
) -> El {
    let staged = stage == "staged";
    let key = format!("{stage}:{}", entry.path);
    let expanded = state.expanded.contains(&key);
    let muted = color(dark::text::MUTED);
    let path = entry.path.clone();
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", &path));
    let prefix = if staged { "project-git-staged" } else { "project-git" };
    let (pid_stage, pid_discard, pid_toggle) = (pid.to_owned(), pid.to_owned(), pid.to_owned());
    let (stage_path, discard_path) = (path.clone(), path.clone());
    let row_button = |key: String, label: String, glyph: &str, ink: rune::Color| {
        button_content(key, &label)
            .help(label)
            .disabled(pending)
            .w(20.0)
            .h(18.0)
            .padding(0.0)
            .center()
            .fill(rune::Color::TRANSPARENT)
            .child(icon(s, glyph, 12.0).pixels_tint(ink))
    };
    let mut actions = row().center_y().gap(2.0).child(
        if staged {
            row_button(format!("project-git-unstage-{path}"), format!("Unstage {path}"), "circle-minus", color(dark::text::SECONDARY))
        } else {
            row_button(format!("project-git-stage-{path}"), format!("Stage {path}"), "circle-plus", color(dark::text::SECONDARY))
        }
        .on_press(move |s: &mut AppState| {
            let p = stage_path.clone();
            run_git_action(
                s,
                &pid_stage,
                move |git, repo| {
                    if staged { git.unstage(vec![p], repo.to_owned()) } else { git.stage(vec![p], repo.to_owned()) }
                        .map(|()| None)
                        .map_err(|e| e.to_string())
                },
                false,
            );
        }),
    );
    if !staged {
        let untracked = stage == "untracked";
        actions = actions.child(el().w(1.0).h(12.0).mx(2.0).fill(color(dark::stroke::SUBTLE))).child(
            row_button(format!("project-git-discard-{path}"), format!("Discard {path} — cannot be undone"), "trash-2", color(dark::status::CRASHED)).on_press_tx(
                move |s: &mut AppState, tx| {
                    s.open_confirmation(
                        crate::Confirmation::ProjectDiscard { project_id: pid_discard.clone(), path: discard_path.clone(), untracked },
                        tx,
                    );
                },
            ),
        );
    }
    let header = row()
        .key(format!("{prefix}-file-{path}"))
        .label(&format!("{} diff for {path}", if expanded { "Hide" } else { "Show" }))
        .role("button")
        .focusable(true)
        .checked(expanded)
        .w_full()
        .px(spacing::MEDIUM)
        .py(5.0)
        .center_y()
        .gap(spacing::SMALL)
        .hover_fill(color(dark::text::PRIMARY).alpha(0.05))
        .child(icon(s, if expanded { "chevron-down" } else { "chevron-right" }, 9.0).pixels_tint(muted))
        .child(kind_badge(change_kind(snapshot, entry), 18.0))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(spacing::X_SMALL)
                .center_y()
                .child(caption(name).font(mono(12.0, 500.0)).color(color(dark::text::PRIMARY)))
                .children((!directory.is_empty()).then(|| caption(directory).font(mono(10.0, 400.0)).color(muted).min_w(0.0).truncate_head())),
        )
        .child(stat_chips(&file_stat(&entry.hunks)))
        .child(actions)
        .on_press(move |s: &mut AppState| {
            if let Some(st) = s.project_git.get_mut(&pid_toggle) {
                if !st.expanded.remove(&key) {
                    st.expanded.insert(key.clone());
                }
            }
        });
    let mut entry_col = col().w_full().child(header);
    if expanded {
        entry_col = entry_col.child(if entry.hunks.is_empty() {
            caption("No textual diff (this may be a binary file).").font(CAPTION2).color(muted).px(spacing::LARGE).pb(spacing::SMALL)
        } else {
            hunks_view(&entry.hunks)
        });
    }
    entry_col
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_url_handles_ssh_https_and_credentials() {
        assert_eq!(web_url("git@github.com:o/r.git", "abc").as_deref(), Some("https://github.com/o/r/commit/abc"));
        assert_eq!(web_url("ssh://git@gitlab.com:22/o/r.git", "abc").as_deref(), Some("https://gitlab.com/o/r/commit/abc"));
        assert_eq!(web_url("https://user:token@github.com/o/r/", "abc").as_deref(), Some("https://github.com/o/r/commit/abc"));
        assert_eq!(web_url("/local/path", "abc"), None);
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_791), (2026, 12, 4));
        assert_eq!(civil(-1), (1969, 12, 31));
    }

    fn commit(sha: &str, parents: &[&str]) -> GitCommit {
        GitCommit {
            sha: sha.into(),
            short_sha: sha.into(),
            parents: parents.iter().map(|p| (*p).into()).collect(),
            author_name: "A".into(),
            author_email: "a@example.invalid".into(),
            author_date: 0.0,
            committer_name: "A".into(),
            committer_email: "a@example.invalid".into(),
            committer_date: 0.0,
            refs: vec![],
            subject: format!("subject {sha}"),
            body: String::new(),
            trailers: HashMap::new(),
            stat: GitDiffStat::default(),
            changed_file_count: 0,
        }
    }

    #[test]
    fn branch_filter_follows_parents_and_unseen_stops_at_marker() {
        let mut state = ProjectGitState::new("/repo");
        // c (feature) and b (main) both descend from a.
        state.commits = Some(Ok(vec![commit("c", &["a"]), commit("b", &["a"]), commit("a", &[])]));
        state.branches = vec![GitBranch { name: "feature".into(), is_current: false, is_remote: false, tip_sha: "c".into(), last_commit_date: None }];
        state.branch_filter = Some("feature".into());
        let shas: Vec<&str> = state.filtered().iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(shas, ["c", "a"]);

        state.branch_filter = None;
        state.search = TextEdit::new("subject b");
        assert_eq!(state.filtered().len(), 1);

        assert!(state.new_commits(true).is_empty(), "a first visit marks nothing");
        state.seen = Some("b".into());
        assert_eq!(state.new_commits(true), HashSet::from(["c".to_owned()]));
        assert!(state.new_commits(false).is_empty());
        state.seen = Some("gone".into());
        assert_eq!(state.new_commits(true).len(), 3, "a vanished marker marks everything");
    }
}
