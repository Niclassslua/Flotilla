use super::*;
use flotilla_core::git::{Git, GitAheadBehind, GitBranch, GitWorktree};
use rune::Tx;
use std::{
    cmp::Ordering,
    collections::HashMap,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Target {
    pub(crate) id: String,
    pub(crate) path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BranchRowData {
    pub(crate) branch: GitBranch,
    pub(crate) ahead_behind: Option<GitAheadBehind>,
    pub(crate) checked_out_elsewhere: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct BranchesSnapshot {
    pub(crate) current_branch: Option<String>,
    pub(crate) default_branch: Option<String>,
    pub(crate) entries: Result<Vec<BranchRowData>, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeletePrompt {
    branch: String,
    merged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BranchMutationKind {
    Create(String),
    Checkout(String),
    Merge(String),
    Delete(String),
    PrepareDelete(String),
}

pub(crate) struct BranchesState {
    target: Option<Target>,
    generation: u64,
    snapshot: Option<BranchesSnapshot>,
    cache: HashMap<String, BranchesSnapshot>,
    read: Option<Receiver<(u64, Target, BranchesSnapshot)>>,
    mutation: Option<Receiver<(u64, Target, BranchMutationKind, Result<Option<String>, String>)>>,
    action_error: Option<String>,
    creating: bool,
    draft: TextEdit,
    confirm_delete: Option<DeletePrompt>,
}

impl Default for BranchesState {
    fn default() -> Self {
        Self {
            target: None,
            generation: 0,
            snapshot: None,
            cache: HashMap::new(),
            read: None,
            mutation: None,
            action_error: None,
            creating: false,
            draft: TextEdit::new(""),
            confirm_delete: None,
        }
    }
}

impl BranchesState {
    pub(crate) fn retarget(&mut self, target: Option<Target>) -> bool {
        if self.target == target {
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.target = target.clone();
        self.read = None;
        self.mutation = None;
        self.action_error = None;
        self.creating = false;
        self.draft = TextEdit::new("");
        self.confirm_delete = None;
        self.snapshot = target
            .as_ref()
            .and_then(|t| self.cache.get(&t.path).cloned());
        true
    }

    pub(crate) fn current_branch(&self) -> Option<&str> {
        self.snapshot
            .as_ref()
            .and_then(|snap| snap.current_branch.as_deref())
    }

    fn is_mutating(&self) -> bool {
        self.mutation.is_some()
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

pub(crate) fn current_branch(s: &AppState) -> Option<&str> {
    s.branches.current_branch()
}

pub(crate) fn refresh(s: &mut AppState) {
    let new_target = target(s);
    s.branches.retarget(new_target);
    let branches = &mut s.branches;
    let Some(target) = branches.target.clone() else {
        return;
    };
    if s.fixture
        || !s.inspector_open
        || s.inspector_tab != super::inspector::Tab::Branches
        || branches.read.is_some()
        || branches.is_mutating()
    {
        return;
    }
    branches.generation = branches.generation.wrapping_add(1);
    let generation = branches.generation;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let snapshot = read_snapshot(&target.path);
        let _ = tx.send((generation, target, snapshot));
    });
    branches.read = Some(rx);
}

pub(crate) fn poll(s: &mut AppState) -> bool {
    let mut changed = s.branches.retarget(target(s));
    let mut refresh_needed = changed;

    if let Some(rx) = &s.branches.read {
        match rx.try_recv() {
            Ok((generation, recv_target, snapshot)) => {
                s.branches.read = None;
                if s.branches.target.as_ref() == Some(&recv_target)
                    && s.branches.generation == generation
                {
                    s.branches.cache.insert(recv_target.path, snapshot.clone());
                    s.branches.snapshot = Some(snapshot);
                    changed = true;
                }
            }
            Err(TryRecvError::Disconnected) => {
                s.branches.read = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    if let Some(rx) = &s.branches.mutation {
        match rx.try_recv() {
            Ok((generation, recv_target, kind, result)) => {
                s.branches.mutation = None;
                if s.branches.target.as_ref() == Some(&recv_target)
                    && s.branches.generation == generation
                {
                    match result {
                        Ok(extra) => {
                            s.branches.action_error = None;
                            match kind {
                                BranchMutationKind::Create(ref name) => {
                                    s.branches.creating = false;
                                    s.branches.draft = TextEdit::new("");
                                    s.log.set_selected_branch(Some(name.clone()));
                                    refresh_needed = true;
                                }
                                BranchMutationKind::Checkout(_)
                                | BranchMutationKind::Merge(_) => {
                                    refresh_needed = true;
                                }
                                BranchMutationKind::Delete(ref name) => {
                                    s.branches.confirm_delete = None;
                                    if s.log.selected_branch() == Some(name.as_str()) {
                                        s.log.set_selected_branch(
                                            s.branches.current_branch().map(str::to_owned),
                                        );
                                    }
                                    refresh_needed = true;
                                }
                                BranchMutationKind::PrepareDelete(ref name) => {
                                    let merged = extra.as_deref() == Some("merged");
                                    s.branches.confirm_delete = Some(DeletePrompt {
                                        branch: name.clone(),
                                        merged,
                                    });
                                }
                            }
                            if matches!(
                                kind,
                                BranchMutationKind::Create(_)
                                    | BranchMutationKind::Checkout(_)
                                    | BranchMutationKind::Merge(_)
                            ) {
                                s.refresh_diff();
                            }
                        }
                        Err(err) => {
                            s.branches.action_error = Some(err);
                        }
                    }
                    changed = true;
                }
            }
            Err(TryRecvError::Disconnected) => {
                s.branches.mutation = None;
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

pub(crate) fn read_snapshot(repo_path: &str) -> BranchesSnapshot {
    let git = Git::new(None, HashMap::new());
    let current_branch = git.current_branch(repo_path.to_owned()).ok();
    let default_branch = git
        .default_branch(repo_path.to_owned())
        .ok()
        .or_else(|| current_branch.clone());

    let entries = (|| -> Result<Vec<BranchRowData>, String> {
        let all_branches = git
            .branches(repo_path.to_owned())
            .map_err(|e| e.to_string())?;
        let worktrees = git
            .list_worktrees(repo_path.to_owned())
            .unwrap_or_default();
        let mut local: Vec<GitBranch> =
            all_branches.into_iter().filter(|b| !b.is_remote).collect();
        sort_branches(&mut local, current_branch.as_deref());

        let rows = local
            .into_iter()
            .map(|branch| {
                let checked_out_elsewhere = is_checked_out_elsewhere(&branch, &worktrees, repo_path);
                let ahead_behind = git
                    .branch_ahead_behind(
                        branch.name.clone(),
                        default_branch.clone(),
                        repo_path.to_owned(),
                    )
                    .ok()
                    .flatten();
                BranchRowData {
                    branch,
                    ahead_behind,
                    checked_out_elsewhere,
                }
            })
            .collect();
        Ok(rows)
    })();

    BranchesSnapshot {
        current_branch,
        default_branch,
        entries,
    }
}

fn sort_branches(branches: &mut [GitBranch], current: Option<&str>) {
    branches.sort_by(|lhs, rhs| {
        let lhs_curr = current == Some(lhs.name.as_str()) || lhs.is_current;
        let rhs_curr = current == Some(rhs.name.as_str()) || rhs.is_current;
        match (lhs_curr, rhs_curr) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            _ => {
                let lhs_date = lhs.last_commit_date.unwrap_or(f64::NEG_INFINITY);
                let rhs_date = rhs.last_commit_date.unwrap_or(f64::NEG_INFINITY);
                rhs_date
                    .partial_cmp(&lhs_date)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| lhs.name.to_lowercase().cmp(&rhs.name.to_lowercase()))
                    .then_with(|| lhs.name.cmp(&rhs.name))
            }
        }
    });
}

fn is_checked_out_elsewhere(branch: &GitBranch, worktrees: &[GitWorktree], repo_path: &str) -> bool {
    let norm_repo = repo_path.trim_end_matches('/');
    worktrees.iter().any(|wt| {
        wt.branch == branch.name && wt.path.trim_end_matches('/') != norm_repo
    })
}

fn execute_mutation(
    repo_path: &str,
    default_branch: Option<&str>,
    kind: &BranchMutationKind,
) -> Result<Option<String>, String> {
    let git = Git::new(None, HashMap::new());
    match kind {
        BranchMutationKind::Create(name) => {
            if !git
                .status(repo_path.to_owned())
                .map_err(|e| e.to_string())?
                .is_empty()
            {
                return Err(
                    "Commit or discard uncommitted changes before switching branches.".into(),
                );
            }
            git.create_and_checkout_branch(name.clone(), repo_path.to_owned())
                .map_err(|e| e.to_string())?;
            Ok(None)
        }
        BranchMutationKind::Checkout(name) => {
            if !git
                .status(repo_path.to_owned())
                .map_err(|e| e.to_string())?
                .is_empty()
            {
                return Err(
                    "Commit or discard uncommitted changes before switching branches.".into(),
                );
            }
            git.checkout(name.clone(), repo_path.to_owned())
                .map_err(|e| e.to_string())?;
            Ok(None)
        }
        BranchMutationKind::Merge(name) => {
            git.merge_branch(name.clone(), repo_path.to_owned())
                .map_err(|e| e.to_string())?;
            Ok(None)
        }
        BranchMutationKind::PrepareDelete(name) => {
            let merged = match default_branch {
                Some(base) => git
                    .is_branch_merged(name.clone(), base.to_owned(), repo_path.to_owned())
                    .map_err(|e| e.to_string())?,
                None => false,
            };
            Ok(Some(if merged { "merged" } else { "unmerged" }.into()))
        }
        BranchMutationKind::Delete(name) => {
            let merged = match default_branch {
                Some(base) => git
                    .is_branch_merged(name.clone(), base.to_owned(), repo_path.to_owned())
                    .unwrap_or(false),
                None => false,
            };
            git.delete_branch(name.clone(), !merged, repo_path.to_owned())
                .map_err(|e| e.to_string())?;
            Ok(None)
        }
    }
}

fn spawn_mutation(s: &mut AppState, kind: BranchMutationKind) {
    if s.fixture || !s.inspector_open || s.branches.is_mutating() {
        return;
    }
    let Some(current_target) = s.branches.target.clone() else {
        return;
    };
    if target(s).as_ref() != Some(&current_target) {
        return;
    }
    let default_branch = s
        .branches
        .snapshot
        .as_ref()
        .and_then(|snap| snap.default_branch.clone());
    s.branches.generation = s.branches.generation.wrapping_add(1);
    let generation = s.branches.generation;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let res = execute_mutation(&current_target.path, default_branch.as_deref(), &kind);
        let _ = tx.send((generation, current_target, kind, res));
    });
    s.branches.mutation = Some(rx);
}

fn start_create_branch(s: &mut AppState, tx: &mut Tx) {
    s.branches.creating = true;
    s.branches.draft = TextEdit::new("");
    tx.focus("branches-name", true);
}

fn cancel_create_branch(s: &mut AppState) {
    s.branches.creating = false;
    s.branches.draft = TextEdit::new("");
}

fn submit_create_branch(s: &mut AppState) {
    let name = s.branches.draft.text.trim().to_owned();
    if name.is_empty() || s.branches.is_mutating() {
        return;
    }
    spawn_mutation(s, BranchMutationKind::Create(name));
}

fn associated_active_session(s: &AppState, branch: &str, repo_path: &str) -> (bool, bool) {
    let mut has_working = false;
    let mut has_active = false;
    let norm_repo = repo_path.trim_end_matches('/');
    for session in &s.sessions {
        let matches = session.working_directory.trim_end_matches('/') == norm_repo
            && s.branches.current_branch() == Some(branch);
        if matches {
            if session.status == Some(SessionStatus::Working) {
                has_working = true;
            }
            if session.status.is_none()
                || matches!(
                    session.status,
                    Some(SessionStatus::Working | SessionStatus::WaitingForInput)
                )
            {
                has_active = true;
            }
        }
    }
    (has_working, has_active)
}

pub(crate) fn view(s: &AppState) -> El {
    let branches = &s.branches;
    let source = target(s);
    let current = source.is_some() && source == branches.target;
    let snapshot = branches.snapshot.as_ref().filter(|_| current);
    let pending = branches.is_mutating();

    let mut content = col().key("inspector-branches").w_full().grow(1.0).min_h(0.0);

    // Error banner (retains branch list)
    if let Some(error) = branches.action_error.as_deref().filter(|_| current) {
        content = content.child(
            row()
                .key("branches-action-error")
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
                    button_content("branches-dismiss-error", "Dismiss error")
                        .child(icon(s, theme::icon_map::XMARK, 11.0))
                        .on_press(|s: &mut AppState| s.branches.action_error = None),
                ),
        );
    }

    // Delete confirmation bar
    if let Some(prompt) = branches.confirm_delete.as_ref().filter(|_| current) {
        let branch_name = prompt.branch.clone();
        let label = if prompt.merged {
            format!("Delete branch '{}'?", prompt.branch)
        } else {
            format!(
                "'{}' has unmerged commits. Force delete?",
                prompt.branch
            )
        };
        content = content.child(
            row()
                .key("branches-delete-prompt")
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .padding(spacing::SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .child(
                    caption(&label)
                        .min_w(0.0)
                        .grow(1.0)
                        .wrap_anywhere(),
                )
                .child(
                    button("branches-delete-cancel", "Cancel")
                        .on_press(|s: &mut AppState| s.branches.confirm_delete = None),
                )
                .child(
                    button("branches-delete-confirm", "Delete")
                        .fill(color(dark::diff::REMOVED))
                        .disabled(pending)
                        .on_press(move |s: &mut AppState| {
                            spawn_mutation(s, BranchMutationKind::Delete(branch_name.clone()));
                        }),
                ),
        );
    }

    // New Branch composer / trigger
    if branches.creating {
        let can_create = !branches.draft.text.trim().is_empty() && !pending;
        content = content.child(
            row()
                .key("branches-composer")
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .padding(spacing::SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .child(
                    field(&branches.draft, "branches-name", "Branch name")
                        .grow(1.0)
                        .min_w(0.0)
                        .on_submit(|s: &mut AppState, _| submit_create_branch(s)),
                )
                .child(
                    button("branches-cancel", "Cancel")
                        .on_press(cancel_create_branch),
                )
                .child(
                    button("branches-create", "Create")
                        .disabled(!can_create)
                        .focusable(can_create)
                        .fill(color(if can_create {
                            dark::accent::OCEAN
                        } else {
                            dark::surfaces::PANEL
                        }))
                        .on_press(submit_create_branch),
                ),
        );
    } else {
        content = content.child(
            row()
                .w_full()
                .h(38.0)
                .center_y()
                .px(spacing::MEDIUM)
                .child(
                    button_content("branches-new", "New Branch")
                        .w_full()
                        .fill(color(dark::surfaces::SIDEBAR))
                        .child(icon(s, "plus", 12.0))
                        .child(caption("New Branch"))
                        .on_press_tx(start_create_branch),
                ),
        );
    }
    content = content.child(rule_line());

    // Branch list / loading / empty / error
    let list = col().key("branches-list").w_full().grow(1.0).min_h(0.0);
    let body = match snapshot.map(|snap| &snap.entries) {
        Some(Ok(entries)) if !entries.is_empty() => {
            let repo_path = source.as_ref().map(|t| t.path.as_str()).unwrap_or("");
            let current_branch = snapshot.and_then(|snap| snap.current_branch.as_deref());
            let mut list = list.scroll(rune::ScrollSpec::default());
            for entry in entries {
                list = list
                    .child(branch_row(
                        s,
                        entry,
                        current_branch,
                        repo_path,
                        pending,
                    ))
                    .child(rule_line());
            }
            list
        }
        Some(Ok(_)) => list
            .center()
            .padding(spacing::MEDIUM)
            .child(text("No Local Branches")),
        Some(Err(err)) => list
            .center()
            .padding(spacing::MEDIUM)
            .child(text("Couldn’t Read Branches"))
            .child(caption(format!("Git error: {err}")).wrap_anywhere()),
        None => list.center().child(caption("Reading branches…")),
    };

    content.child(body)
}

fn branch_row(
    s: &AppState,
    entry: &BranchRowData,
    current_branch: Option<&str>,
    repo_path: &str,
    pending: bool,
) -> El {
    let name = &entry.branch.name;
    let is_current = current_branch == Some(name.as_str()) || entry.branch.is_current;
    let (has_working, has_active) = associated_active_session(s, name, repo_path);

    let checkout_disabled = is_current || entry.checked_out_elsewhere || pending;
    let merge_disabled = is_current || pending;
    let delete_disabled = is_current || entry.checked_out_elsewhere || has_active || pending;

    let dot_color = if has_working {
        dark::status::WORKING
    } else if is_current {
        dark::accent::OCEAN
    } else {
        dark::stroke::MEDIUM
    };

    let mut info = col().min_w(0.0).grow(1.0).gap(2.0).child(
        row()
            .center_y()
            .gap(spacing::X_SMALL)
            .child(
                caption(name)
                    .font(theme::MONO_CAPTION)
                    .color(color(if is_current {
                        dark::accent::OCEAN
                    } else {
                        dark::text::PRIMARY
                    }))
                    .truncate_middle()
                    .min_w(0.0),
            ),
    );

    let mut meta = row().center_y().gap(spacing::X_SMALL);
    if is_current {
        meta = meta.child(caption("Current").color(color(dark::accent::OCEAN)));
    }
    if let Some(ab) = entry.ahead_behind {
        if ab.ahead > 0 || ab.behind > 0 {
            meta = meta.child(
                caption(format!("↑{} ↓{}", ab.ahead, ab.behind)).font(theme::MONO_CAPTION),
            );
        }
    }
    if entry.checked_out_elsewhere {
        meta = meta.child(caption("Worktree"));
    }
    info = info.child(meta);

    let name_commits = name.clone();
    let name_checkout = name.clone();
    let name_merge = name.clone();
    let name_delete = name.clone();

    row()
        .key(format!("branches-row-{name}"))
        .w_full()
        .min_h(44.0)
        .center_y()
        .gap(spacing::SMALL)
        .px(spacing::MEDIUM)
        .fill(color(if is_current {
            dark::surfaces::ELEVATED
        } else {
            dark::surfaces::SIDEBAR
        }))
        .child(
            el().w(7.0)
                .h(7.0)
                .radius(3.5)
                .fill(color(dot_color)),
        )
        .child(info)
        .child(
            row()
                .center_y()
                .gap(2.0)
                .child(
                    button_content(format!("branches-commits-{name}"), "View commits")
                        .child(icon(s, "git", 11.0))
                        .help("View commits")
                        .on_press(move |s: &mut AppState| {
                            s.log.set_selected_branch(Some(name_commits.clone()));
                            s.inspector_tab = super::inspector::Tab::Log;
                            super::inspector_log::refresh(s);
                        }),
                )
                .child(
                    button_content(format!("branches-checkout-{name}"), "Checkout")
                        .disabled(checkout_disabled)
                        .focusable(!checkout_disabled)
                        .child(icon(s, "check", 11.0))
                        .help(if is_current {
                            "Current branch"
                        } else if entry.checked_out_elsewhere {
                            "Checked out in another worktree"
                        } else {
                            "Checkout branch"
                        })
                        .on_press(move |s: &mut AppState| {
                            spawn_mutation(s, BranchMutationKind::Checkout(name_checkout.clone()));
                        }),
                )
                .child(
                    button_content(format!("branches-merge-{name}"), "Merge into current")
                        .disabled(merge_disabled)
                        .focusable(!merge_disabled)
                        .child(icon(s, "arrow-up", 11.0))
                        .help("Merge into current branch")
                        .on_press(move |s: &mut AppState| {
                            spawn_mutation(s, BranchMutationKind::Merge(name_merge.clone()));
                        }),
                )
                .child(
                    button_content(format!("branches-delete-{name}"), "Delete branch")
                        .disabled(delete_disabled)
                        .focusable(!delete_disabled)
                        .child(icon(s, "trash-2", 11.0))
                        .help(if is_current {
                            "The current branch cannot be deleted"
                        } else if entry.checked_out_elsewhere {
                            "Checked out in another worktree"
                        } else if has_active {
                            "Active session on this branch"
                        } else {
                            "Delete branch"
                        })
                        .on_press(move |s: &mut AppState| {
                            spawn_mutation(
                                s,
                                BranchMutationKind::PrepareDelete(name_delete.clone()),
                            );
                        }),
                ),
        )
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
                "flotilla-branches-test-{name}-{}",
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
    fn isolated_repo_branch_listing_and_actions() {
        let repo = TempRepo::new("actions");
        let path = repo.path_str();

        // Create and switch to feature/auth
        execute_mutation(&path, Some("main"), &BranchMutationKind::Create("feature/auth".into()))
            .expect("create feature/auth");
        std::fs::write(repo.dir.join("auth.txt"), "token\n").unwrap();
        repo.git(&["add", "auth.txt"]);
        repo.git(&["commit", "-m", "feat: add auth"]);

        let snap = read_snapshot(&path);
        assert_eq!(snap.current_branch.as_deref(), Some("feature/auth"));
        let entries = snap.entries.expect("branch list");
        assert_eq!(entries[0].branch.name, "feature/auth");
        assert_eq!(entries[1].branch.name, "main");
        assert_eq!(
            entries[0].ahead_behind,
            Some(GitAheadBehind { ahead: 1, behind: 0 })
        );

        // Dirty working tree blocks checkout
        std::fs::write(repo.dir.join("auth.txt"), "dirty\n").unwrap();
        let err = execute_mutation(&path, Some("main"), &BranchMutationKind::Checkout("main".into()))
            .unwrap_err();
        assert!(err.contains("uncommitted changes"));
        repo.git(&["checkout", "--", "auth.txt"]);

        // Clean checkout back to main, merge feature/auth, and delete it
        execute_mutation(&path, Some("main"), &BranchMutationKind::Checkout("main".into()))
            .expect("checkout main");
        execute_mutation(&path, Some("main"), &BranchMutationKind::Merge("feature/auth".into()))
            .expect("merge feature/auth");
        let prep = execute_mutation(
            &path,
            Some("main"),
            &BranchMutationKind::PrepareDelete("feature/auth".into()),
        )
        .expect("prepare delete");
        assert_eq!(prep.as_deref(), Some("merged"));
        execute_mutation(&path, Some("main"), &BranchMutationKind::Delete("feature/auth".into()))
            .expect("delete feature/auth");

        let snap_after = read_snapshot(&path);
        let names: Vec<_> = snap_after
            .entries
            .unwrap()
            .into_iter()
            .map(|e| e.branch.name)
            .collect();
        assert_eq!(names, vec!["main"]);
    }

    #[test]
    fn retarget_discards_stale_results_and_preserves_worktree_scope() {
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

        assert!(state.branches.retarget(Some(target_a.clone())));
        let gen_a = state.branches.generation;
        let (tx, rx) = mpsc::channel();
        state.branches.read = Some(rx);

        // Switch to session B while A's read is in flight
        assert!(state.branches.retarget(Some(target_b.clone())));
        let snap_a = BranchesSnapshot {
            current_branch: Some("branch-a".into()),
            default_branch: Some("main".into()),
            entries: Ok(vec![]),
        };
        let _ = tx.send((gen_a, target_a, snap_a));

        // Even if a stale message arrives, target_b's state must not adopt branch-a
        assert_ne!(state.branches.current_branch(), Some("branch-a"));
        assert_eq!(state.branches.target.as_ref(), Some(&target_b));
    }
}
