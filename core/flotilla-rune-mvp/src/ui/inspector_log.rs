use super::*;
use flotilla_core::git::{Git, GitCommit, GitCommitDetail, GitFileChangeKind};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

const LOG_PAGE_SIZE: i64 = 100;
pub(crate) const ALL_BRANCHES: &str = "__all__";

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Target {
    pub(crate) id: String,
    pub(crate) path: String,
}

#[derive(Clone, Debug)]
struct LogSnapshot {
    branches: Vec<String>,
    resolved_branch: Option<String>,
    commits: Result<Vec<GitCommit>, String>,
    has_more: bool,
    append: bool,
}

#[derive(Clone, Debug)]
struct LogCacheEntry {
    branches: Vec<String>,
    selected_branch: Option<String>,
    commits: Option<Result<Vec<GitCommit>, String>>,
    has_more: bool,
    selected_sha: Option<String>,
    detail: Option<Result<GitCommitDetail, String>>,
}

pub(crate) struct LogState {
    target: Option<Target>,
    generation: u64,
    detail_generation: u64,
    branches: Vec<String>,
    selected_branch: Option<String>,
    branch_menu_open: bool,
    commits: Option<Result<Vec<GitCommit>, String>>,
    has_more: bool,
    loading_more: bool,
    read: Option<Receiver<(u64, Target, Option<String>, LogSnapshot)>>,
    selected_sha: Option<String>,
    detail: Option<Result<GitCommitDetail, String>>,
    detail_read: Option<Receiver<(u64, Target, String, Result<GitCommitDetail, String>)>>,
    cache: HashMap<String, LogCacheEntry>,
}

impl Default for LogState {
    fn default() -> Self {
        Self {
            target: None,
            generation: 0,
            detail_generation: 0,
            branches: Vec::new(),
            selected_branch: None,
            branch_menu_open: false,
            commits: None,
            has_more: false,
            loading_more: false,
            read: None,
            selected_sha: None,
            detail: None,
            detail_read: None,
            cache: HashMap::new(),
        }
    }
}

impl LogState {
    pub(crate) fn selected_branch(&self) -> Option<&str> {
        self.selected_branch.as_deref()
    }

    pub(crate) fn set_selected_branch(&mut self, branch: Option<String>) {
        if self.selected_branch != branch {
            self.selected_branch = branch;
            self.branch_menu_open = false;
            self.commits = None;
            self.has_more = false;
            self.loading_more = false;
            self.read = None;
            self.selected_sha = None;
            self.detail = None;
            self.detail_read = None;
            self.generation = self.generation.wrapping_add(1);
            self.detail_generation = self.detail_generation.wrapping_add(1);
            self.save_cache();
        }
    }

    pub(crate) fn retarget(&mut self, target: Option<Target>) -> bool {
        if self.target == target {
            return false;
        }
        self.save_cache();
        self.generation = self.generation.wrapping_add(1);
        self.detail_generation = self.detail_generation.wrapping_add(1);
        self.target = target.clone();
        self.read = None;
        self.detail_read = None;
        self.loading_more = false;
        self.branch_menu_open = false;

        if let Some(cached) = target.as_ref().and_then(|t| self.cache.get(&t.path)) {
            self.branches = cached.branches.clone();
            self.selected_branch = cached.selected_branch.clone();
            self.commits = cached.commits.clone();
            self.has_more = cached.has_more;
            self.selected_sha = cached.selected_sha.clone();
            self.detail = cached.detail.clone();
        } else {
            self.branches.clear();
            self.selected_branch = None;
            self.commits = None;
            self.has_more = false;
            self.selected_sha = None;
            self.detail = None;
        }
        true
    }

    fn save_cache(&mut self) {
        let Some(target) = &self.target else {
            return;
        };
        self.cache.insert(
            target.path.clone(),
            LogCacheEntry {
                branches: self.branches.clone(),
                selected_branch: self.selected_branch.clone(),
                commits: self.commits.clone(),
                has_more: self.has_more,
                selected_sha: self.selected_sha.clone(),
                detail: self.detail.clone(),
            },
        );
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

pub(crate) fn refresh(s: &mut AppState) {
    let new_target = target(s);
    s.log.retarget(new_target);
    let log = &mut s.log;
    let Some(target) = log.target.clone() else {
        return;
    };
    if s.fixture
        || !s.inspector_open
        || s.inspector_tab != super::inspector::Tab::Log
        || log.read.is_some()
    {
        return;
    }
    log.generation = log.generation.wrapping_add(1);
    let generation = log.generation;
    let requested_branch = log.selected_branch.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let snapshot = read_log_page(&target.path, requested_branch.as_deref(), 0, false);
        let _ = tx.send((generation, target, requested_branch, snapshot));
    });
    log.read = Some(rx);
}

fn load_more(s: &mut AppState) {
    let log = &mut s.log;
    let Some(target) = log.target.clone() else {
        return;
    };
    if s.fixture || !log.has_more || log.loading_more || log.read.is_some() {
        return;
    }
    let skip = match &log.commits {
        Some(Ok(commits)) => commits.len() as i64,
        _ => return,
    };
    log.loading_more = true;
    log.generation = log.generation.wrapping_add(1);
    let generation = log.generation;
    let requested_branch = log.selected_branch.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let snapshot = read_log_page(&target.path, requested_branch.as_deref(), skip, true);
        let _ = tx.send((generation, target, requested_branch, snapshot));
    });
    log.read = Some(rx);
}

pub(crate) fn load_commit_detail(s: &mut AppState, sha: String) {
    let new_target = target(s);
    s.log.retarget(new_target);
    let log = &mut s.log;
    let Some(target) = log.target.clone() else {
        return;
    };
    log.selected_sha = Some(sha.clone());
    log.detail = None;
    if s.fixture {
        return;
    }
    log.detail_generation = log.detail_generation.wrapping_add(1);
    let generation = log.detail_generation;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let git = Git::new(None, HashMap::new());
        let detail = git
            .commit_detail(sha.clone(), target.path.clone())
            .map_err(|e| e.to_string());
        let _ = tx.send((generation, target, sha, detail));
    });
    log.detail_read = Some(rx);
}

pub(crate) fn reload_selected_detail(s: &mut AppState) {
    if let Some(sha) = s.log.selected_sha.clone() {
        load_commit_detail(s, sha);
    }
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = s.log.retarget(target(s));
    let refresh_needed = changed;

    if let Some(rx) = &s.log.read {
        match rx.try_recv() {
            Ok((generation, recv_target, _requested, snapshot)) => {
                s.log.read = None;
                s.log.loading_more = false;
                if s.log.target.as_ref() == Some(&recv_target) && s.log.generation == generation {
                    if !snapshot.branches.is_empty() {
                        s.log.branches = snapshot.branches;
                    }
                    if s.log.selected_branch.is_none() {
                        s.log.selected_branch = snapshot.resolved_branch;
                    }
                    s.log.has_more = snapshot.has_more;
                    if snapshot.append {
                        if let (Some(Ok(existing)), Ok(page)) =
                            (&mut s.log.commits, snapshot.commits)
                        {
                            let known: HashSet<String> =
                                existing.iter().map(|c| c.sha.clone()).collect();
                            for commit in page {
                                if !known.contains(&commit.sha) {
                                    existing.push(commit);
                                }
                            }
                        }
                    } else {
                        s.log.commits = Some(snapshot.commits);
                    }
                    s.log.save_cache();
                    changed = true;
                }
            }
            Err(TryRecvError::Disconnected) => {
                s.log.read = None;
                s.log.loading_more = false;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    if let Some(rx) = &s.log.detail_read {
        match rx.try_recv() {
            Ok((generation, recv_target, sha, detail)) => {
                s.log.detail_read = None;
                if s.log.target.as_ref() == Some(&recv_target)
                    && s.log.detail_generation == generation
                    && s.log.selected_sha.as_deref() == Some(sha.as_str())
                {
                    s.log.detail = Some(detail);
                    s.log.save_cache();
                    changed = true;
                }
            }
            Err(TryRecvError::Disconnected) => {
                s.log.detail_read = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    if refresh_needed {
        refresh(s);
        changed = true;
    }
    changed
}

fn read_log_page(
    repo_path: &str,
    requested_branch: Option<&str>,
    skip: i64,
    append: bool,
) -> LogSnapshot {
    let git = Git::new(None, HashMap::new());
    let branches: Vec<String> = git
        .branches(repo_path.to_owned())
        .unwrap_or_default()
        .into_iter()
        .filter(|b| !b.is_remote)
        .map(|b| b.name)
        .collect();
    let current = git.current_branch(repo_path.to_owned()).ok();

    let resolved_branch = requested_branch
        .map(str::to_owned)
        .or_else(|| current.clone())
        .or_else(|| branches.first().cloned());

    let commits = match resolved_branch.as_deref() {
        Some(ALL_BRANCHES) => git.log_all(repo_path.to_owned(), skip, LOG_PAGE_SIZE),
        Some(branch) => git.log(
            repo_path.to_owned(),
            Some(branch.to_owned()),
            skip,
            LOG_PAGE_SIZE,
        ),
        None => Ok(Vec::new()),
    }
    .map_err(|e| e.to_string());

    let has_more = commits
        .as_ref()
        .is_ok_and(|list| list.len() as i64 == LOG_PAGE_SIZE);

    LogSnapshot {
        branches,
        resolved_branch,
        commits,
        has_more,
        append,
    }
}

fn branch_filter_label(selected: Option<&str>) -> &str {
    match selected {
        Some(ALL_BRANCHES) => "All branches",
        Some(branch) => branch,
        None => "Branch",
    }
}

pub(crate) fn view(s: &AppState) -> El {
    let log = &s.log;
    let source = target(s);
    let current = source.is_some() && source == log.target;
    let selected_branch = if current {
        log.selected_branch.as_deref()
    } else {
        None
    };

    let commit_count = if current {
        match &log.commits {
            Some(Ok(list)) => list.len(),
            _ => 0,
        }
    } else {
        0
    };

    let mut content = col().key("inspector-log").w_full().grow(1.0).min_h(0.0);

    // Toolbar with branch filter picker and commit count
    let toolbar = row()
        .key("log-toolbar")
        .w_full()
        .h(38.0)
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::MEDIUM)
        .child(
            button_content("log-branch", "Filter commits by branch")
                .child(icon(s, "git", 11.0))
                .child(
                    caption(branch_filter_label(selected_branch))
                        .font(theme::MONO_CAPTION)
                        .truncate_middle()
                        .min_w(0.0),
                )
                .child(icon(s, "chevron-down", 10.0))
                .on_press(|s: &mut AppState| {
                    s.log.branch_menu_open = !s.log.branch_menu_open;
                }),
        )
        .child(el().grow(1.0))
        .child(caption(format!("{commit_count}")).font(theme::MONO_CAPTION));

    content = content.child(toolbar).child(rule_line());

    // Branch filter dropdown menu when open
    if current && log.branch_menu_open {
        let mut menu = col()
            .key("log-branch-menu")
            .w_full()
            .padding(spacing::SMALL)
            .gap(2.0)
            .fill(color(dark::surfaces::ELEVATED));
        menu = menu.child(branch_option_row(
            s,
            "log-branch-option-all",
            "All branches",
            ALL_BRANCHES,
            selected_branch == Some(ALL_BRANCHES),
        ));
        for branch in &log.branches {
            menu = menu.child(branch_option_row(
                s,
                format!("log-branch-option-{branch}"),
                branch,
                branch,
                selected_branch == Some(branch.as_str()),
            ));
        }
        content = content.child(menu).child(rule_line());
    }

    // Commit list
    let list = col().key("log-list").w_full().grow(1.0).min_h(0.0);
    let body = if current {
        match &log.commits {
            Some(Ok(commits)) if !commits.is_empty() => {
                let mut list = list.scroll(rune::ScrollSpec::default());
                for commit in commits {
                    let is_selected = log.selected_sha.as_deref() == Some(commit.sha.as_str());
                    let sha = commit.sha.clone();
                    list = list
                        .child(commit_row(commit, is_selected).on_press(move |s: &mut AppState| {
                            load_commit_detail(s, sha.clone());
                        }))
                        .child(rule_line());
                }
                if log.has_more {
                    list = list.child(
                        row()
                            .w_full()
                            .center()
                            .padding(spacing::SMALL)
                            .child(
                                button(
                                    "log-load-more",
                                    if log.loading_more {
                                        "Loading…"
                                    } else {
                                        "Load more"
                                    },
                                )
                                .disabled(log.loading_more)
                                .on_press(load_more),
                            ),
                    );
                }
                list
            }
            Some(Ok(_)) => list
                .center()
                .padding(spacing::MEDIUM)
                .child(text("No Commits"))
                .child(caption("This branch has no commit history.")),
            Some(Err(err)) => list
                .center()
                .padding(spacing::MEDIUM)
                .child(text("Couldn’t Read Commits"))
                .child(caption(format!("Git error: {err}")).wrap_anywhere()),
            None => list.center().child(caption("Reading commits…")),
        }
    } else {
        list.center().child(caption("Reading commits…"))
    };

    content = content.child(body);

    // Commit detail panel when a commit is selected
    if current {
        if let Some(sha) = log.selected_sha.as_deref() {
            content = content
                .child(rule_line())
                .child(commit_detail_panel(s, sha, log.detail.as_ref()));
        }
    }

    content
}

fn branch_option_row(
    s: &AppState,
    key: impl Into<String>,
    label: &str,
    value: &str,
    selected: bool,
) -> El {
    let value_owned = value.to_owned();
    let mut row_btn = button_content(key, label)
        .w_full()
        .fill(color(if selected {
            dark::stroke::MEDIUM
        } else {
            dark::surfaces::PANEL
        }))
        .on_press(move |s: &mut AppState| {
            s.log.set_selected_branch(Some(value_owned.clone()));
            refresh(s);
        });
    if selected {
        row_btn = row_btn.child(icon(s, "check", 11.0));
    }
    row_btn.child(caption(label).font(theme::MONO_CAPTION).truncate_middle())
}

fn commit_row(commit: &GitCommit, selected: bool) -> El {
    row()
        .key(format!("log-commit-{}", commit.short_sha))
        .label(format!("{}: {}", commit.short_sha, commit.subject))
        .role("button")
        .focusable(true)
        .w_full()
        .min_h(38.0)
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::MEDIUM)
        .fill(color(if selected {
            dark::surfaces::ELEVATED
        } else {
            dark::surfaces::SIDEBAR
        }))
        .hover_fill(color(dark::stroke::SUBTLE))
        .focus_border(color(dark::accent::OCEAN))
        .child(
            caption(&commit.short_sha)
                .font(theme::MONO_CAPTION)
                .color(color(dark::accent::OCEAN)),
        )
        .child(
            caption(&commit.subject)
                .color(color(dark::text::PRIMARY))
                .min_w(0.0)
                .grow(1.0)
                .truncate_middle(),
        )
        .child(
            caption(&commit.author_name)
                .font(theme::MONO_CAPTION)
                .max_lines(1),
        )
}

fn commit_detail_panel(
    s: &AppState,
    sha: &str,
    detail: Option<&Result<GitCommitDetail, String>>,
) -> El {
    let short = &sha[..sha.len().min(7)];
    let header = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .child(caption(format!("Commit {short}")).font(theme::MONO_CAPTION))
        .child(el().grow(1.0))
        .child(
            button_content("log-detail-reload", "Reload commit detail")
                .child(icon(s, "rotate-ccw", 11.0))
                .on_press(reload_selected_detail),
        )
        .child(
            button_content("log-detail-close", "Close commit detail")
                .child(icon(s, theme::icon_map::XMARK, 11.0))
                .on_press(|s: &mut AppState| {
                    s.log.selected_sha = None;
                    s.log.detail = None;
                    s.log.detail_read = None;
                }),
        );

    let mut panel = col()
        .key("log-detail")
        .w_full()
        .max_h(260.0)
        .fill(color(dark::surfaces::PANEL))
        .child(header)
        .child(rule_line());

    let body = match detail {
        Some(Ok(detail)) => {
            let mut body = col()
                .w_full()
                .gap(spacing::X_SMALL)
                .padding(spacing::MEDIUM)
                .scroll(rune::ScrollSpec::default())
                .child(text(&detail.commit.subject).wrap_anywhere())
                .child(
                    caption(format!(
                        "{} <{}>",
                        detail.commit.author_name, detail.commit.author_email
                    ))
                    .wrap_anywhere(),
                );
            if !detail.commit.body.trim().is_empty() {
                body = body.child(caption(detail.commit.body.trim()).wrap_anywhere());
            }
            body = body.child(rule_line()).child(
                caption(format!("{} changed files", detail.files.len()))
                    .font(theme::MONO_CAPTION),
            );
            for file in &detail.files {
                let (kind, ink) = match file.kind {
                    GitFileChangeKind::Added => ("A", dark::diff::ADDED),
                    GitFileChangeKind::Deleted => ("D", dark::diff::REMOVED),
                    GitFileChangeKind::Renamed | GitFileChangeKind::Copied => {
                        ("R", dark::status::REVIEW)
                    }
                    _ => ("M", dark::status::WAITING),
                };
                let path_text = match &file.previous_path {
                    Some(prev) => format!("{prev} → {}", file.path),
                    None => file.path.clone(),
                };
                body = body.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(spacing::SMALL)
                        .child(
                            caption(kind)
                                .font(theme::MONO_CAPTION)
                                .color(color(ink)),
                        )
                        .child(
                            caption(path_text)
                                .font(theme::MONO_CAPTION)
                                .min_w(0.0)
                                .grow(1.0)
                                .truncate_middle(),
                        ),
                );
            }
            body
        }
        Some(Err(err)) => col()
            .w_full()
            .padding(spacing::MEDIUM)
            .gap(spacing::X_SMALL)
            .child(text("Couldn’t Load Commit"))
            .child(caption(err).wrap_anywhere()),
        None => col()
            .w_full()
            .padding(spacing::MEDIUM)
            .center()
            .child(caption("Loading commit detail…")),
    };

    panel = panel.child(body);
    panel
}

fn rule_line() -> El {
    el().w_full()
        .h(borders::THIN)
        .fill(color(dark::stroke::SUBTLE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    struct TempRepo {
        dir: PathBuf,
    }

    impl TempRepo {
        fn new(name: &str) -> Self {
            let unique = format!(
                "flotilla-log-test-{name}-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let dir = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Self { dir };
            repo.git(&["init", "-b", "main"]);
            repo.git(&["config", "user.email", "test@flotilla.dev"]);
            repo.git(&["config", "user.name", "Flotilla Test"]);
            std::fs::write(repo.dir.join("README.md"), "init\n").unwrap();
            repo.git(&["add", "README.md"]);
            repo.git(&["commit", "-m", "init"]);
            repo
        }

        fn git(&self, args: &[&str]) {
            let out = Command::new("git")
                .args(args)
                .current_dir(&self.dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        }

        fn path_str(&self) -> String {
            self.dir.to_string_lossy().into_owned()
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn branch_filtering_commit_selection_and_detail_reload() {
        let repo = TempRepo::new("filter");
        let path = repo.path_str();

        repo.git(&["checkout", "-b", "feature/auth"]);
        std::fs::write(repo.dir.join("auth.txt"), "token\n").unwrap();
        repo.git(&["add", "auth.txt"]);
        repo.git(&["commit", "-m", "feat: add auth"]);

        repo.git(&["checkout", "main"]);
        std::fs::write(repo.dir.join("main.txt"), "main\n").unwrap();
        repo.git(&["add", "main.txt"]);
        repo.git(&["commit", "-m", "chore: main"]);

        let main_snap = read_log_page(&path, Some("main"), 0, false);
        let main_subjects: Vec<_> = main_snap
            .commits
            .as_ref()
            .unwrap()
            .iter()
            .map(|c| c.subject.as_str())
            .collect();
        assert_eq!(main_subjects, vec!["chore: main", "init"]);

        let feat_snap = read_log_page(&path, Some("feature/auth"), 0, false);
        let feat_subjects: Vec<_> = feat_snap
            .commits
            .as_ref()
            .unwrap()
            .iter()
            .map(|c| c.subject.as_str())
            .collect();
        assert_eq!(feat_subjects, vec!["feat: add auth", "init"]);

        let all_snap = read_log_page(&path, Some(ALL_BRANCHES), 0, false);
        let all_commits = all_snap.commits.unwrap();
        assert_eq!(all_commits.len(), 3);

        // Commit detail load & reload
        let sha = feat_snap.commits.unwrap()[0].sha.clone();
        let git = Git::new(None, HashMap::new());
        let detail = git.commit_detail(sha, path).unwrap();
        assert_eq!(detail.commit.subject, "feat: add auth");
        assert_eq!(detail.files.len(), 1);
        assert_eq!(detail.files[0].path, "auth.txt");
    }

    #[test]
    fn retarget_preserves_worktree_scope_and_discards_stale_results() {
        let mut state = AppState::default();
        state.fixture = true;
        state.inspector_open = true;

        let target_a = Target {
            id: "sess-a".into(),
            path: "/tmp/wt-a".into(),
        };
        let target_b = Target {
            id: "sess-b".into(),
            path: "/tmp/wt-b".into(),
        };

        assert!(state.log.retarget(Some(target_a.clone())));
        state.log.set_selected_branch(Some("feature/a".into()));
        let gen_a = state.log.generation;
        let (tx, rx) = mpsc::channel();
        state.log.read = Some(rx);

        // Switch to session B while A's read is in flight
        assert!(state.log.retarget(Some(target_b.clone())));
        let stale = LogSnapshot {
            branches: vec!["feature/a".into()],
            resolved_branch: Some("feature/a".into()),
            commits: Ok(vec![]),
            has_more: false,
            append: false,
        };
        let _ = tx.send((gen_a, target_a.clone(), Some("feature/a".into()), stale));

        // Target B must remain clean and not adopt A's branch filter
        assert_eq!(state.log.target.as_ref(), Some(&target_b));
        assert_eq!(state.log.selected_branch(), None);

        // Switching back to session A restores A's cached worktree scope
        assert!(state.log.retarget(Some(target_a.clone())));
        assert_eq!(state.log.selected_branch(), Some("feature/a"));
    }
}
