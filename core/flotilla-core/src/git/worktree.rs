//! Worktree planning, creation, safety-guarded removal, and trash sweeping.

use std::path::{Path, PathBuf};
use uuid::Uuid;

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
    let res = git.run_raw(&["worktree", "add", "-b", branch, destination], base_path, None)?;
    if res.exit_code == 0 {
        return Ok(GitWorktree {
            branch: branch.to_string(),
            path: destination.to_string(),
            is_main_worktree: false,
        });
    }

    let _ = git.delete_branch_best_effort(branch, true, base_path);
    if path_existed || res.stderr.contains("already exists") {
        if res.stderr.contains("a branch named") {
            return Err(GitError::BranchAlreadyExists { branch: branch.to_string() });
        }
        return Err(GitError::WorktreePathAlreadyExists { path: destination.to_string() });
    }
    Err(GitError::CommandFailed { exit_code: res.exit_code, stderr: res.stderr })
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

/// O(1) rename into a trash directory on the same volume, swept in background
/// (and at launch if interrupted) — portable across macOS and Linux (B7).
fn move_aside(directory: &Path) -> Option<(PathBuf, PathBuf)> {
    let parent = directory.parent()?;
    let trash_dir = parent.join(TRASH_DIR_NAME);
    std::fs::create_dir_all(&trash_dir).ok()?;
    let name = directory.file_name()?.to_string_lossy();
    let dest = trash_dir.join(format!("{}-{name}", Uuid::new_v4()));
    if std::fs::rename(directory, &dest).is_ok() {
        Some((trash_dir, dest))
    } else {
        let _ = std::fs::remove_dir(&trash_dir);
        None
    }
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

    let target_path = matching.map(|r| r.worktree.path.as_str()).unwrap_or(path);
    let mut failure: Option<GitError> = None;

    if let Some((trash_dir, trashed)) = move_aside(Path::new(target_path)) {
        let _ = git.run_raw(&["worktree", "prune"], repo_path, None);
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(&trashed);
            let _ = std::fs::remove_dir(&trash_dir);
        });
    } else {
        let res = git.run_raw(&["worktree", "remove", target_path, "--force"], repo_path, None)?;
        if res.exit_code != 0 {
            if res.stderr.to_lowercase().contains("locked") {
                return Err(GitError::CommandFailed { exit_code: res.exit_code, stderr: res.stderr });
            }
            failure = Some(GitError::CommandFailed { exit_code: res.exit_code, stderr: res.stderr });
            if Path::new(target_path).exists() {
                let _ = std::fs::remove_dir_all(target_path);
            }
            let _ = git.run_raw(&["worktree", "prune"], repo_path, None);
            if !Path::new(target_path).exists() {
                failure = None;
            }
        }
    }

    if delete_branch {
        let _ = git.delete_branch_best_effort(branch, true, repo_path);
    }
    match failure {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

/// Sweeps leftover `.flotilla-trash` directories under `base_dir` synchronously.
pub fn sweep_worktree_trash_sync(base_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(base_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name() == TRASH_DIR_NAME {
            let _ = std::fs::remove_dir_all(&path);
        } else if path.is_dir() {
            let nested = path.join(TRASH_DIR_NAME);
            if nested.is_dir() {
                let _ = std::fs::remove_dir_all(&nested);
            }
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
