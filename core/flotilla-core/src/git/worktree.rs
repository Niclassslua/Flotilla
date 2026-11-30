//! Worktree planning, creation, safety-guarded removal, and trash sweeping.

use std::path::{Path, PathBuf};

use super::commands::{Git, GitError};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CheckoutDecision {
    UseExistingCheckout { path: String },
    CreateWorktree { base_path: String, branch: String, destination: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitWorktree {
    pub branch: String,
    pub path: String,
    pub is_main_worktree: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorktreeRecord {
    pub worktree: GitWorktree,
    pub is_locked: bool,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn plan_checkout(
    use_new_worktree: bool,
    project_root: String,
    worktree_base_directory: String,
    branch_name: String,
) -> CheckoutDecision {
    if !use_new_worktree {
        return CheckoutDecision::UseExistingCheckout { path: project_root };
    }
    let destination = Path::new(&worktree_base_directory)
        .join(&branch_name)
        .to_string_lossy()
        .into_owned();
    CheckoutDecision::CreateWorktree {
        base_path: project_root,
        branch: branch_name,
        destination,
    }
}

pub(crate) fn list_worktree_records(git: &Git, repo_path: &str) -> Result<Vec<WorktreeRecord>, GitError> {
    let out = git.run_checked(&["worktree", "list", "--porcelain"], repo_path)?;
    let mut records = Vec::new();
    let mut current_path: Option<String> = None;
    let mut current_branch: Option<String> = None;
    let mut current_locked = false;

    let flush = |records: &mut Vec<WorktreeRecord>,
                 path: &mut Option<String>,
                 branch: &mut Option<String>,
                 locked: &mut bool| {
        if let Some(p) = path.take() {
            let b = branch.take().unwrap_or_else(|| "(detached)".to_string());
            let is_main = records.is_empty();
            records.push(WorktreeRecord {
                worktree: GitWorktree { branch: b, path: p, is_main_worktree: is_main },
                is_locked: *locked,
            });
        }
        *branch = None;
        *locked = false;
    };

    for line in out.stdout.split('\n') {
        if line.is_empty() {
            flush(&mut records, &mut current_path, &mut current_branch, &mut current_locked);
        } else if let Some(p) = line.strip_prefix("worktree ") {
            current_path = Some(p.to_string());
        } else if let Some(r) = line.strip_prefix("branch ") {
            current_branch = Some(r.strip_prefix("refs/heads/").unwrap_or(r).to_string());
        } else if line == "locked" || line.starts_with("locked ") {
            current_locked = true;
        }
    }
    flush(&mut records, &mut current_path, &mut current_branch, &mut current_locked);
    Ok(records)
}

pub(crate) fn create_worktree(
    git: &Git,
    base_path: &str,
    branch: &str,
    destination: &str,
) -> Result<GitWorktree, GitError> {
    // Check branch existence *before* `worktree add -b` so a localized git or
    // path-collision error can never delete a pre-existing branch (B3).
    if git.branch_exists(branch, base_path)? {
        return Err(GitError::BranchAlreadyExists { branch: branch.to_string() });
    }
    let path_existed = Path::new(destination).exists();
    if path_existed && (!Path::new(destination).is_dir()
        || std::fs::read_dir(destination).map_or(true, |mut entries| entries.next().is_some())) {
        return Err(GitError::WorktreePathAlreadyExists { path: destination.to_string() });
    }
    if let Some(parent) = Path::new(destination).ancestors().skip(1).find(|p| p.exists()) {
        if !parent.is_dir() {
            return Err(GitError::CommandFailed { exit_code: 128, stderr: format!("{} is not a directory", parent.display()) });
        }
    }
    let res = git.run_raw(&["worktree", "add", "-b", branch, destination], base_path, None)?;
    if res.exit_code == 0 {
        return Ok(GitWorktree {
            branch: branch.to_string(),
            path: destination.to_string(),
            is_main_worktree: false,
        });
    }

    if res.stderr.contains("already exists a branch named") {
        return Err(GitError::BranchAlreadyExists { branch: branch.to_string() });
    }
    if res.stderr.contains("already exists") && res.stderr.contains(destination) {
        return Err(GitError::WorktreePathAlreadyExists { path: destination.to_string() });
    }
    // shortcut: a failed add may leave its branch, until ownership can be proven safely.
    let mut stderr = res.stderr;
    if git.branch_exists(branch, base_path).unwrap_or(false) {
        stderr.push_str(&format!("\nBranch {branch} exists and was retained."));
    }
    Err(GitError::CommandFailed { exit_code: res.exit_code, stderr })
}

fn normalize_path_for_comparison(raw: &str) -> String {
    let p = std::fs::canonicalize(raw)
        .unwrap_or_else(|_| clean_path(Path::new(raw)))
        .to_string_lossy()
        .into_owned();
    #[cfg(target_os = "macos")]
    if let Some(stripped) = p.strip_prefix("/private/") {
        return format!("/{stripped}");
    }
    p
}

fn clean_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

const TRASH_DIR_NAME: &str = ".flotilla-trash";
const TRASH_MARKER: &str = ".flotilla-owned";

fn is_owned_trash(directory: &Path) -> bool {
    let marker = directory.join(TRASH_MARKER);
    std::fs::symlink_metadata(directory).is_ok_and(|m| m.is_dir())
        && std::fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == b"Flotilla worktree trash".len() as u64)
        && std::fs::read(marker).is_ok_and(|contents| contents == b"Flotilla worktree trash")
}

pub(crate) fn remove_worktree(
    git: &Git,
    path: &str,
    repo_path: &str,
    branch: &str,
    delete_branch: bool,
) -> Result<(), GitError> {
    let norm_path = normalize_path_for_comparison(path);
    let norm_repo = normalize_path_for_comparison(repo_path);

    if norm_path.is_empty() || norm_path == "/" {
        return Err(GitError::InvalidWorktreePath { path: path.to_string() });
    }
    let prefix = format!("{norm_path}/");
    if norm_path == norm_repo || norm_repo.starts_with(&prefix) {
        return Err(GitError::CannotRemoveMainWorktree { path: path.to_string() });
    }

    let records = list_worktree_records(git, repo_path)?;
    let matching = records
        .iter()
        .find(|r| normalize_path_for_comparison(&r.worktree.path) == norm_path);

    if let Some(rec) = matching {
        if rec.worktree.is_main_worktree {
            return Err(GitError::CannotRemoveMainWorktree { path: path.to_string() });
        }
        if rec.is_locked {
            return Err(GitError::CommandFailed {
                exit_code: 128,
                stderr: format!("'{}' is a locked working tree", rec.worktree.path),
            });
        }
    } else if Path::new(path).exists() {
        return Err(GitError::NotAWorktree { path: path.to_string() });
    } else {
        if delete_branch {
            let _ = git.delete_branch_best_effort(branch, true, repo_path);
        }
        return Ok(());
    }

    let target_path = matching.unwrap().worktree.path.as_str();
    // Keep the registration and lock checks in Git during removal. A raw
    // rename or recursive fallback could remove a newly locked/replaced path.
    git.run_checked(&["worktree", "remove", "--force", target_path], repo_path)?;
    if delete_branch {
        let _ = git.delete_branch_best_effort(branch, true, repo_path);
    }
    Ok(())
}

/// Sweeps leftover `.flotilla-trash` directories under `base_dir` synchronously.
pub fn sweep_worktree_trash_sync(base_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(base_dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) { continue; }
        let path = entry.path();
        let trash = if entry.file_name() == TRASH_DIR_NAME { path } else { path.join(TRASH_DIR_NAME) };
        // shortcut: unmarked legacy trash remains, until it can be identified safely.
        if is_owned_trash(&trash) {
            let _ = std::fs::remove_dir_all(trash);
        }
    }
}

/// Sweeps leftover `.flotilla-trash` directories in the background at app launch.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn sweep_worktree_trash(base_directory: String) {
    std::thread::spawn(move || {
        sweep_worktree_trash_sync(Path::new(&base_directory));
    });
}
