//! Git command execution layer backed by `runtime::command`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

use super::parsers::{
    parse_branches, parse_log, parse_name_status, parse_numstat, parse_unified_diff, DiffStage,
    FileDiff, FileDiffHunk, GitBranch, GitCommit, GitDiffStat, GitFileChangeKind,
};
use super::worktree::{
    create_worktree as wt_create, list_worktree_records, remove_worktree as wt_remove, GitWorktree,
};
use crate::runtime::{locate_executable, run_command, CommandOutput, CommandSpec};
use crate::transcript::civil_from_days;

pub const LOG_FORMAT: &str =
    "%x1e%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%D%x1f%s%x1f%b";
/// `--numstat` inflates every blob a commit touches to tell text from binary,
/// so one commit adding a build directory (~10k files) cost ~3.6s per log.
/// Blobs past this size count as binary unread; their numstat is `-` anyway.
const LOG_BIG_FILE_THRESHOLD: &str = "core.bigFileThreshold=1m";
pub const EMPTY_TREE_SHA: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const SHARED_ATTRIBUTION_DIR: &str = ".flotilla/sessions";

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum GitError {
    CommandFailed { exit_code: i32, stderr: String },
    BranchAlreadyExists { branch: String },
    WorktreePathAlreadyExists { path: String },
    NothingToCommit,
    PushRejected { stderr: String },
    NoRemoteConfigured,
    CommitNotFound { sha: String },
    CannotRemoveMainWorktree { path: String },
    NotAWorktree { path: String },
    InvalidWorktreePath { path: String },
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CommandFailed { exit_code, stderr } => {
                let d = stderr.trim();
                if d.is_empty() { write!(f, "git exited with code {exit_code}") } else { write!(f, "git exited with code {exit_code}: {d}") }
            }
            Self::BranchAlreadyExists { branch } => write!(f, "A branch named '{branch}' already exists."),
            Self::WorktreePathAlreadyExists { path } => write!(f, "A worktree already exists at {path}."),
            Self::NothingToCommit => write!(f, "There are no staged changes to commit."),
            Self::PushRejected { stderr } => {
                let d = stderr.trim();
                if d.is_empty() { write!(f, "The push was rejected.") } else { write!(f, "The push was rejected: {d}") }
            }
            Self::NoRemoteConfigured => write!(f, "This branch has no configured remote to push to."),
            Self::CommitNotFound { sha } => write!(f, "No commit found for '{sha}'."),
            Self::CannotRemoveMainWorktree { path } => write!(f, "Cannot remove main worktree at {path}."),
            Self::NotAWorktree { path } => write!(f, "The path {path} is not a registered secondary worktree."),
            Self::InvalidWorktreePath { path } => write!(f, "The worktree path {path} is invalid."),
        }
    }
}

impl std::error::Error for GitError {}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitStatusEntry {
    pub path: String,
    pub index_status: String,
    pub worktree_status: String,
}

impl GitStatusEntry {
    pub fn is_untracked(&self) -> bool {
        self.index_status == "?" && self.worktree_status == "?"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitChangesSnapshot {
    pub status: Vec<GitStatusEntry>,
    pub staged: Vec<FileDiff>,
    pub unstaged: Vec<FileDiff>,
    pub untracked: Vec<FileDiff>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitAheadBehind {
    pub ahead: u32,
    pub behind: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitCommitDetailFile {
    pub path: String,
    pub previous_path: Option<String>,
    pub kind: GitFileChangeKind,
    pub hunks: Vec<FileDiffHunk>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitCommitDetail {
    pub commit: GitCommit,
    pub files: Vec<GitCommitDetailFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitCommitIdentity {
    pub sha: String,
    pub author_email: String,
    pub author_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitAttributionEntry {
    pub sha: String,
    pub markers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct GitFileChurnEntry {
    pub path: String,
    pub lines: i64,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Git {
    executable: String,
    environment_overrides: HashMap<String, String>,
    timeout_ms: u64,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl Git {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn new(executable: Option<String>, environment_overrides: HashMap<String, String>) -> Self {
        let exe = executable
            .filter(|s| !s.is_empty())
            .or_else(|| locate_executable("git".into(), None, None, vec![]))
            .unwrap_or_else(|| "git".into());
        Self { executable: exe, environment_overrides, timeout_ms: 60_000 }
    }

    pub fn current_branch(&self, repo_path: String) -> Result<String, GitError> {
        let out = self.run_checked(&["rev-parse", "--abbrev-ref", "HEAD"], &repo_path)?;
        Ok(out.stdout.trim().to_string())
    }

    pub fn status(&self, repo_path: String) -> Result<Vec<GitStatusEntry>, GitError> {
        self.status_entries(&repo_path, &["status", "--porcelain=v1", "-z"])
    }

    pub fn diff(&self, repo_path: String, staged: bool) -> Result<Vec<FileDiff>, GitError> {
        let args: &[&str] = if staged { &["diff", "--no-color", "--cached"] } else { &["diff", "--no-color"] };
        let out = self.run_checked(args, &repo_path)?;
        let stage = if staged { DiffStage::Staged } else { DiffStage::Unstaged };
        Ok(parse_unified_diff(out.stdout).into_iter().map(|mut d| { d.stage = stage; d }).collect())
    }

    pub fn diff_branch(&self, base: String, repo_path: String) -> Result<Vec<FileDiff>, GitError> {
        let mb = self.run_raw(&["merge-base", "HEAD", &base], &repo_path, None)?;
        if mb.exit_code != 0 || mb.stdout.trim().is_empty() {
            return Ok(vec![]);
        }
        let merge_base = mb.stdout.trim().to_string();
        let out = self.run_checked(&["diff", "--no-color", &merge_base], &repo_path)?;
        Ok(parse_unified_diff(out.stdout))
    }

    pub fn changes(&self, repo_path: String) -> Result<GitChangesSnapshot, GitError> {
        let status = self.file_status(&repo_path)?;
        let staged = self.diff(repo_path.clone(), true)?;
        let unstaged = self.diff(repo_path.clone(), false)?;
        let untracked = status
            .iter()
            .filter(|e| e.is_untracked())
            .map(|e| untracked_file_diff(&repo_path, &e.path))
            .collect();
        Ok(GitChangesSnapshot { status, staged, unstaged, untracked })
    }

    pub fn diff_stat(&self, repo_path: String) -> Result<GitDiffStat, GitError> {
        let staged = self.run_checked(&["diff", "--numstat", "--cached"], &repo_path)?;
        let unstaged = self.run_checked(&["diff", "--numstat"], &repo_path)?;
        let status = self.status(repo_path.clone())?;
        let s = parse_numstat(staged.stdout);
        let u = parse_numstat(unstaged.stdout);
        let mut additions = s.additions + u.additions;
        for entry in status.iter().filter(|e| e.is_untracked()) {
            if let Ok(data) = std::fs::read(Path::new(&repo_path).join(&entry.path)) {
                if !data.contains(&0) {
                    additions += line_count(&data);
                }
            }
        }
        Ok(GitDiffStat {
            files: status.len() as i64,
            additions,
            deletions: s.deletions + u.deletions,
        })
    }

    pub fn list_worktrees(&self, repo_path: String) -> Result<Vec<GitWorktree>, GitError> {
        Ok(list_worktree_records(self, &repo_path)?.into_iter().map(|r| r.worktree).collect())
    }

    pub fn create_worktree(&self, base_path: String, branch: String, destination: String) -> Result<GitWorktree, GitError> {
        wt_create(self, &base_path, &branch, &destination)
    }

    pub fn remove_worktree(&self, path: String, repo_path: String, branch: String, delete_branch: bool) -> Result<(), GitError> {
        wt_remove(self, &path, &repo_path, &branch, delete_branch)
    }

    pub fn stage(&self, paths: Vec<String>, repo_path: String) -> Result<(), GitError> {
        if paths.is_empty() { return Ok(()); }
        let mut args = vec!["add".to_string(), "--".to_string()];
        args.extend(paths);
        self.run_checked_vec(args, &repo_path, None)?;
        Ok(())
    }

    pub fn unstage(&self, paths: Vec<String>, repo_path: String) -> Result<(), GitError> {
        if paths.is_empty() { return Ok(()); }
        let renames = self.run_checked(
            &["diff", "--cached", "--name-status", "-z", "--find-renames", "--diff-filter=R"],
            &repo_path,
        )?;
        let mut args = vec!["--literal-pathspecs".into(), "restore".into(), "--staged".into(), "--".into()];
        let mut fields = renames.stdout.split_terminator('\0');
        // The Changes row exposes the destination. Restore both index paths in one command.
        while let (Some(_), Some(source), Some(destination)) =
            (fields.next(), fields.next(), fields.next())
        {
            if paths.iter().any(|path| path == destination) {
                args.push(source.into());
            }
        }
        args.extend(paths.iter().cloned());
        let error = match self.run_checked_vec(args, &repo_path, None) {
            Ok(_) => return Ok(()),
            Err(error) => error,
        };
        let unborn = self
            .run_checked(&["status", "--porcelain=v2", "--branch", "-uno"], &repo_path)
            .is_ok_and(|status| status.stdout.lines().next() == Some("# branch.oid (initial)"));
        if !unborn {
            return Err(error);
        }

        // A path-scoped reset uses the empty tree on an unborn branch and only updates the index.
        let mut args = vec!["--literal-pathspecs".into(), "reset".into(), "-q".into(), "--".into()];
        args.extend(paths);
        self.run_checked_vec(args, &repo_path, None).map(|_| ())
    }

    pub fn discard(&self, paths: Vec<String>, repo_path: String) -> Result<(), GitError> {
        if paths.is_empty() { return Ok(()); }
        let status = self.status(repo_path.clone())?;
        let untracked_set: HashSet<String> = status.into_iter().filter(|e| e.is_untracked()).map(|e| e.path).collect();
        let (untracked, tracked): (Vec<String>, Vec<String>) = paths.into_iter().partition(|p| untracked_set.contains(p));
        if !tracked.is_empty() {
            let mut args = vec!["restore".to_string(), "--worktree".to_string(), "--".to_string()];
            args.extend(tracked);
            self.run_checked_vec(args, &repo_path, None)?;
        }
        if !untracked.is_empty() {
            let mut args = vec!["clean".to_string(), "-f".to_string(), "--".to_string()];
            args.extend(untracked);
            self.run_checked_vec(args, &repo_path, None)?;
        }
        Ok(())
    }

    /// Apply exactly the kind of discard the user confirmed, leaving the index untouched.
    pub fn discard_file(&self, path: String, repo_path: String, untracked: bool) -> Result<(), GitError> {
        let changes = self.file_status(&repo_path)?;
        let matches = changes.iter().any(|entry| {
            entry.path == path && entry.is_untracked() == untracked && entry.worktree_status != " "
        });
        let is_directory = Path::new(&repo_path).join(&path).symlink_metadata()
            .is_ok_and(|metadata| metadata.is_dir());
        if !matches || is_directory {
            return Err(GitError::CommandFailed {
                exit_code: 1,
                stderr: "The file's changes no longer match the discard confirmation.".into(),
            });
        }
        let args = if untracked {
            ["--literal-pathspecs", "clean", "-f", "--", &path]
        } else {
            ["--literal-pathspecs", "restore", "--worktree", "--", &path]
        };
        self.run_checked(&args, &repo_path).map(|_| ())
    }

    pub fn commit(&self, message: String, repo_path: String, extra_environment: HashMap<String, String>) -> Result<(), GitError> {
        let out = self.run_raw_env(&["commit", "-m", &message], &repo_path, None, extra_environment)?;
        if out.exit_code == 0 {
            return Ok(());
        }
        if out.stdout.contains("nothing to commit") || out.stderr.contains("nothing to commit") {
            return Err(GitError::NothingToCommit);
        }
        Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr })
    }

    pub fn push(&self, branch: String, repo_path: String) -> Result<(), GitError> {
        let has_upstream = self.run_raw(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"], &repo_path, None)?.exit_code == 0;
        let args: Vec<&str> = if has_upstream { vec!["push"] } else { vec!["push", "--set-upstream", "origin", &branch] };
        let out = self.run_raw(&args, &repo_path, None)?;
        if out.exit_code == 0 {
            return Ok(());
        }
        let lower = out.stderr.to_lowercase();
        if lower.contains("rejected") || lower.contains("non-fast-forward") {
            return Err(GitError::PushRejected { stderr: out.stderr });
        }
        if lower.contains("no configured push destination") || lower.contains("does not appear to be a git repository") {
            return Err(GitError::NoRemoteConfigured);
        }
        Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr })
    }

    pub fn fetch(&self, repo_path: String) -> Result<(), GitError> {
        self.run_checked(&["fetch"], &repo_path)?;
        Ok(())
    }

    pub fn log(&self, repo_path: String, ref_name: Option<String>, skip: i64, max_count: i64) -> Result<Vec<GitCommit>, GitError> {
        let target = ref_name.filter(|s| !s.is_empty());
        self.run_log(&repo_path, target.as_deref(), false, skip, max_count)
    }

    pub fn log_all(&self, repo_path: String, skip: i64, max_count: i64) -> Result<Vec<GitCommit>, GitError> {
        self.run_log(&repo_path, None, true, skip, max_count)
    }

    pub fn log_graph(&self, repo_path: String, skip: i64, max_count: i64) -> Result<Vec<GitCommit>, GitError> {
        let args = vec![
            "-c".into(), LOG_BIG_FILE_THRESHOLD.into(),
            "log".into(), "--all".into(), "--topo-order".into(), "--no-color".into(),
            "--decorate=full".into(), "--numstat".into(),
            format!("--skip={}", skip.max(0)),
            format!("--max-count={}", max_count.max(1)),
            format!("--format={LOG_FORMAT}"),
            "--".into(),
        ];
        let out = self.run_raw_vec(args, &repo_path, None, HashMap::new())?;
        if out.exit_code != 0 {
            if indicates_empty_history(&out.stderr) { return Ok(vec![]); }
            return Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr });
        }
        Ok(parse_log(out.stdout))
    }

    pub fn commit_detail(&self, sha: String, repo_path: String) -> Result<GitCommitDetail, GitError> {
        let format_flag = format!("--format={LOG_FORMAT}");
        let log_out = self.run_checked(&["log", "--no-color", "--decorate=full", "--numstat", "--max-count=1", &format_flag, &sha, "--"], &repo_path)?;
        let patch_out = self.run_checked(&["show", "--no-color", "--format=", "--patch", "--find-renames", &sha, "--"], &repo_path)?;
        let ns_out = self.run_checked(&["show", "--no-color", "--format=", "--name-status", "--find-renames", &sha, "--"], &repo_path)?;
        let commit = parse_log(log_out.stdout).into_iter().next().ok_or(GitError::CommitNotFound { sha })?;
        Ok(GitCommitDetail { commit, files: attach_hunks(parse_name_status(ns_out.stdout), parse_unified_diff(patch_out.stdout)) })
    }

    pub fn unpushed_shas(&self, repo_path: String, ref_name: Option<String>) -> Result<Vec<String>, GitError> {
        let target = ref_name.filter(|s| !s.is_empty()).unwrap_or_else(|| "HEAD".into());
        let range = format!("{target}@{{u}}..{target}");
        let out = self.run_raw(&["rev-list", &range], &repo_path, None)?;
        if out.exit_code != 0 { return Ok(vec![]); }
        Ok(out.stdout.split('\n').filter(|s| !s.is_empty()).map(String::from).collect())
    }

    pub fn commits_on_branch(&self, branch: String, base: String, repo_path: String) -> Result<Vec<String>, GitError> {
        if branch.is_empty() || base.is_empty() || branch == base { return Ok(vec![]); }
        let range = format!("{base}..{branch}");
        let out = self.run_raw(&["rev-list", &range], &repo_path, None)?;
        if out.exit_code != 0 { return Ok(vec![]); }
        Ok(out.stdout.split('\n').filter(|s| !s.is_empty()).map(String::from).collect())
    }

    pub fn added_attribution_markers(&self, shas: Vec<String>, repo_path: String) -> Result<Vec<GitAttributionEntry>, GitError> {
        if shas.is_empty() { return Ok(vec![]); }
        let mut args = vec![
            "log", "--no-walk=unsorted", "--no-renames", "--diff-merges=off",
            "--diff-filter=A", "--name-only", "--no-color", "--format=%x1e%H",
        ]
        .into_iter().map(String::from).collect::<Vec<_>>();
        args.extend(shas);
        args.push("--".into());
        args.push(SHARED_ATTRIBUTION_DIR.into());
        let out = self.run_raw_vec(args, &repo_path, None, HashMap::new())?;
        if out.exit_code != 0 { return Ok(vec![]); }

        let mut entries = Vec::new();
        for (sha, paths) in parse_added_markers(&out.stdout) {
            let parent = format!("{sha}^");
            let mut introduced = Vec::new();
            for path in paths {
                let earlier = self.run_raw(&["log", "--max-count=1", "--format=%H", "--no-renames", "--diff-filter=A", &parent, "--", &path], &repo_path, None)?;
                if earlier.stdout.trim().is_empty() {
                    introduced.push(path);
                }
            }
            if !introduced.is_empty() {
                entries.push(GitAttributionEntry { sha, markers: introduced });
            }
        }
        Ok(entries)
    }

    pub fn file_contents(&self, repo_path: String, path: String, revision: String) -> Result<Option<String>, GitError> {
        let spec = format!("{revision}:{path}");
        let out = self.run_raw(&["show", "--no-color", &spec], &repo_path, None)?;
        Ok((out.exit_code == 0).then_some(out.stdout))
    }

    pub fn commit_identities(&self, repo_path: String, since_unix: i64) -> Result<Vec<GitCommitIdentity>, GitError> {
        let since_flag = format!("--since={}", format_utc_ymdhms(since_unix));
        let out = self.run_raw(&["log", "--all", "--no-merges", "--no-color", &since_flag, "--format=%H%x09%ae%x09%at"], &repo_path, None)?;
        if out.exit_code != 0 {
            if indicates_empty_history(&out.stderr) { return Ok(vec![]); }
            return Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr });
        }
        Ok(out.stdout.split('\n').filter_map(|line| {
            let mut f = line.split('\t');
            let (Some(sha), Some(email), Some(t)) = (f.next(), f.next(), f.next()) else { return None; };
            Some(GitCommitIdentity { sha: sha.into(), author_email: email.into(), author_time: t.parse().ok()? })
        }).collect())
    }

    pub fn patch_id_of_commit(&self, sha: String, repo_path: String) -> Result<Option<String>, GitError> {
        self.patch_id(&["show", "--no-color", "--format=", &sha], &repo_path)
    }

    pub fn patch_id_range(&self, base: Option<String>, tip: String, repo_path: String) -> Result<Option<String>, GitError> {
        let base_ref = base.as_deref().unwrap_or(EMPTY_TREE_SHA);
        self.patch_id(&["diff", "--no-color", base_ref, &tip], &repo_path)
    }

    pub fn common_git_directory(&self, repo_path: String) -> Result<Option<String>, GitError> {
        let out = self.run_raw(&["rev-parse", "--git-common-dir"], &repo_path, None)?;
        if out.exit_code != 0 { return Ok(None); }
        let raw = out.stdout.trim();
        if raw.is_empty() { return Ok(None); }
        let p = Path::new(raw);
        let full = if p.is_absolute() { p.to_path_buf() } else { Path::new(&repo_path).join(p) };
        let canonical = std::fs::canonicalize(&full).unwrap_or(full);
        Ok(Some(canonical.to_string_lossy().into_owned()))
    }

    pub fn current_hooks_path(&self, repo_path: String) -> Result<String, GitError> {
        let out = self.run_checked(&["rev-parse", "--git-path", "hooks"], &repo_path)?;
        Ok(out.stdout.trim().to_string())
    }

    pub fn remote_url(&self, repo_path: String) -> Result<Option<String>, GitError> {
        let out = self.run_raw(&["remote", "get-url", "origin"], &repo_path, None)?;
        if out.exit_code != 0 { return Ok(None); }
        let trimmed = out.stdout.trim();
        Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
    }

    pub fn file_churn(&self, repo_path: String, since_unix: i64) -> Result<Vec<GitFileChurnEntry>, GitError> {
        let since_flag = format!("--since={since_unix}");
        let out = self.run_checked(&["log", &since_flag, "--no-merges", "--numstat", "--format=%x00"], &repo_path)?;
        let mut counts: HashMap<String, i64> = HashMap::new();
        for line in out.stdout.split('\n').filter(|l| !l.is_empty() && *l != "\0") {
            let fields: Vec<&str> = line.split('\t').filter(|f| !f.is_empty()).collect();
            if fields.len() >= 3 {
                if let (Ok(a), Ok(d)) = (fields[0].parse::<i64>(), fields[1].parse::<i64>()) {
                    *counts.entry(fields[2].to_string()).or_default() += a + d;
                }
            }
        }
        Ok(counts.into_iter().map(|(path, lines)| GitFileChurnEntry { path, lines }).collect())
    }

    pub fn branches(&self, repo_path: String) -> Result<Vec<GitBranch>, GitError> {
        let format = "%(refname:short)%09%(HEAD)%09%(objectname)%09%(refname)%09%(committerdate:unix)";
        let fmt_flag = format!("--format={format}");
        let out = self.run_raw(&["for-each-ref", &fmt_flag, "refs/heads", "refs/remotes"], &repo_path, None)?;
        Ok(if out.exit_code == 0 { parse_branches(out.stdout) } else { vec![] })
    }

    pub fn default_branch(&self, repo_path: String) -> Result<String, GitError> {
        let remote_head = self.run_raw(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"], &repo_path, None)?;
        if remote_head.exit_code == 0 {
            let remote_name = remote_head.stdout.trim();
            let local_name = remote_name.strip_prefix("origin/").unwrap_or(remote_name);
            let ref_path = format!("refs/heads/{local_name}");
            let local = self.run_raw(&["show-ref", "--verify", "--quiet", &ref_path], &repo_path, None)?;
            return Ok(if local.exit_code == 0 { local_name } else { remote_name }.to_string());
        }
        for candidate in ["main", "master"] {
            let ref_path = format!("refs/heads/{candidate}");
            if self.run_raw(&["show-ref", "--verify", "--quiet", &ref_path], &repo_path, None)?.exit_code == 0 {
                return Ok(candidate.to_string());
            }
        }
        if let Some(main_wt) = self.list_worktrees(repo_path.clone())?.into_iter().find(|w| w.is_main_worktree) {
            if main_wt.branch != "(detached)" { return Ok(main_wt.branch); }
        }
        self.current_branch(repo_path)
    }

    pub fn changes_compared(&self, base: String, repo_path: String) -> Result<Vec<GitCommitDetailFile>, GitError> {
        let mb = self.run_checked(&["merge-base", "HEAD", &base], &repo_path)?;
        let merge_base = mb.stdout.trim().to_string();
        if merge_base.is_empty() { return Ok(vec![]); }
        self.changes_against(&merge_base, &repo_path)
    }

    pub fn uncommitted_changes(&self, repo_path: String) -> Result<Vec<GitCommitDetailFile>, GitError> {
        let has_head = self.run_raw(&["rev-parse", "--verify", "HEAD"], &repo_path, None)?.exit_code == 0;
        if !has_head {
            return self.untracked_detail_files(&repo_path, &HashSet::new());
        }
        self.changes_against("HEAD", &repo_path)
    }

    pub fn checkout(&self, branch: String, repo_path: String) -> Result<(), GitError> {
        self.run_checked(&["switch", &branch], &repo_path)?;
        Ok(())
    }

    pub fn create_and_checkout_branch(&self, branch: String, repo_path: String) -> Result<(), GitError> {
        if self.branch_exists(&branch, &repo_path)? {
            return Err(GitError::BranchAlreadyExists { branch });
        }
        let out = self.run_raw(&["switch", "-c", &branch], &repo_path, None)?;
        if out.exit_code == 0 { return Ok(()); }
        if out.stderr.contains("already exists") {
            return Err(GitError::BranchAlreadyExists { branch });
        }
        Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr })
    }

    pub fn delete_branch(&self, branch: String, force: bool, repo_path: String) -> Result<(), GitError> {
        self.run_checked(&["branch", if force { "-D" } else { "-d" }, &branch], &repo_path)?;
        Ok(())
    }

    pub fn is_branch_merged(&self, branch: String, base: String, repo_path: String) -> Result<bool, GitError> {
        let out = self.run_raw(&["merge-base", "--is-ancestor", &branch, &base], &repo_path, None)?;
        match out.exit_code {
            0 => Ok(true),
            1 => Ok(false),
            code => Err(GitError::CommandFailed { exit_code: code, stderr: out.stderr }),
        }
    }

    pub fn merge_branch(&self, branch: String, repo_path: String) -> Result<(), GitError> {
        self.run_checked(&["merge", "--no-edit", &branch], &repo_path)?;
        Ok(())
    }

    pub fn branch_ahead_behind(
        &self,
        branch: String,
        upstream_or_base: Option<String>,
        repo_path: String,
    ) -> Result<Option<GitAheadBehind>, GitError> {
        let base = match upstream_or_base.filter(|s| !s.is_empty()) {
            Some(base) => base,
            None => {
                let upstream_ref = format!("{branch}@{{u}}");
                let out = self.run_raw(
                    &["rev-parse", "--abbrev-ref", "--symbolic-full-name", &upstream_ref],
                    &repo_path,
                    None,
                )?;
                if out.exit_code != 0 {
                    return Ok(None);
                }
                let resolved = out.stdout.trim();
                if resolved.is_empty() {
                    return Ok(None);
                }
                resolved.to_string()
            }
        };
        if base == branch {
            return Ok(Some(GitAheadBehind { ahead: 0, behind: 0 }));
        }
        let range = format!("{base}...{branch}");
        let out = self.run_raw(&["rev-list", "--left-right", "--count", &range], &repo_path, None)?;
        if out.exit_code != 0 {
            return Ok(None);
        }
        let mut parts = out.stdout.trim().split_whitespace();
        let (Some(behind), Some(ahead)) = (parts.next(), parts.next()) else {
            return Ok(None);
        };
        let behind = behind.parse::<u32>().unwrap_or(0);
        let ahead = ahead.parse::<u32>().unwrap_or(0);
        Ok(Some(GitAheadBehind { ahead, behind }))
    }
}

impl Git {
    fn file_status(&self, repo_path: &str) -> Result<Vec<GitStatusEntry>, GitError> {
        self.status_entries(repo_path, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])
    }

    fn status_entries(&self, repo_path: &str, args: &[&str]) -> Result<Vec<GitStatusEntry>, GitError> {
        let out = self.run_checked(args, repo_path)?;
        let parts: Vec<&str> = out.stdout.split('\0').collect();
        let mut entries = Vec::new();
        let mut i = 0;
        while i < parts.len() {
            let part = parts[i];
            let mut chars = part.chars();
            let (Some(idx), Some(wt), Some(_)) = (chars.next(), chars.next(), chars.next()) else {
                i += 1;
                continue;
            };
            let path = chars.as_str().to_string();
            if matches!(idx, 'R' | 'C') || matches!(wt, 'R' | 'C') {
                i += 1;
            }
            entries.push(GitStatusEntry {
                path,
                index_status: idx.to_string(),
                worktree_status: wt.to_string(),
            });
            i += 1;
        }
        Ok(entries)
    }

    fn run_log(
        &self,
        repo_path: &str,
        ref_name: Option<&str>,
        all: bool,
        skip: i64,
        max_count: i64,
    ) -> Result<Vec<GitCommit>, GitError> {
        let mut args = vec![
            "-c".into(), LOG_BIG_FILE_THRESHOLD.into(),
            "log".into(), "--no-color".into(), "--decorate=full".into(), "--numstat".into(),
            format!("--skip={}", skip.max(0)),
            format!("--max-count={}", max_count.max(1)),
            format!("--format={LOG_FORMAT}"),
        ];
        if all {
            args.push("--all".into());
        } else if let Some(r) = ref_name {
            args.push(r.to_string());
        }
        args.push("--".into());
        let out = self.run_raw_vec(args, repo_path, None, HashMap::new())?;
        if out.exit_code != 0 {
            if indicates_empty_history(&out.stderr) { return Ok(vec![]); }
            return Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr });
        }
        Ok(parse_log(out.stdout))
    }

    pub(crate) fn branch_exists(&self, branch: &str, repo_path: &str) -> Result<bool, GitError> {
        let ref_path = format!("refs/heads/{branch}");
        Ok(self.run_raw(&["show-ref", "--verify", "--quiet", &ref_path], repo_path, None)?.exit_code == 0)
    }

    pub(crate) fn delete_branch_best_effort(&self, branch: &str, force: bool, repo_path: &str) -> Result<(), GitError> {
        let _ = self.run_raw(&["branch", if force { "-D" } else { "-d" }, branch], repo_path, None)?;
        Ok(())
    }

    /// Pushes and fetches can outlast the 60 s a local `status` needs.
    pub(crate) fn with_timeout(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    pub(crate) fn run_checked(&self, args: &[&str], repo_path: &str) -> Result<CommandOutput, GitError> {
        self.run_checked_vec(args.iter().map(|s| s.to_string()).collect(), repo_path, None)
    }

    fn run_checked_vec(&self, args: Vec<String>, repo_path: &str, stdin: Option<Vec<u8>>) -> Result<CommandOutput, GitError> {
        let out = self.run_raw_vec(args, repo_path, stdin, HashMap::new())?;
        if out.exit_code == 0 { Ok(out) } else { Err(GitError::CommandFailed { exit_code: out.exit_code, stderr: out.stderr }) }
    }

    pub(crate) fn run_raw(&self, args: &[&str], repo_path: &str, stdin: Option<Vec<u8>>) -> Result<CommandOutput, GitError> {
        self.run_raw_env(args, repo_path, stdin, HashMap::new())
    }

    fn run_raw_env(&self, args: &[&str], repo_path: &str, stdin: Option<Vec<u8>>, extra_env: HashMap<String, String>) -> Result<CommandOutput, GitError> {
        self.run_raw_vec(args.iter().map(|s| s.to_string()).collect(), repo_path, stdin, extra_env)
    }

    pub(crate) fn run_raw_vec(&self, args: Vec<String>, repo_path: &str, stdin: Option<Vec<u8>>, extra_env: HashMap<String, String>) -> Result<CommandOutput, GitError> {
        let mut env = self.environment_overrides.clone();
        env.extend(extra_env);
        env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
        // Pin git's message language so localized stderr never breaks parsing (B3).
        env.insert("LC_ALL".into(), "C.UTF-8".into());
        env.insert("LANGUAGE".into(), "C".into());
        run_command(
            CommandSpec {
                executable: self.executable.clone(),
                arguments: args,
                working_directory: Some(repo_path.to_string()),
                environment_overrides: env,
                removed_environment_keys: Vec::new(),
                stdin,
                timeout_ms: Some(self.timeout_ms),
            },
            None,
        )
        .map_err(|e| GitError::CommandFailed { exit_code: -1, stderr: e.to_string() })
    }

    fn patch_id(&self, git_args: &[&str], repo_path: &str) -> Result<Option<String>, GitError> {
        let diff_out = self.run_raw(git_args, repo_path, None)?;
        if diff_out.exit_code != 0 { return Ok(None); }
        let id_out = self.run_raw(&["patch-id", "--stable"], repo_path, Some(diff_out.stdout.into_bytes()))?;
        if id_out.exit_code != 0 { return Ok(None); }
        Ok(id_out.stdout.split_whitespace().next().map(String::from))
    }

    fn changes_against(&self, ref_name: &str, repo_path: &str) -> Result<Vec<GitCommitDetailFile>, GitError> {
        let patch = self.run_checked(&["diff", "--no-color", "--find-renames", ref_name, "--"], repo_path)?;
        let ns = self.run_checked(&["diff", "--no-color", "--name-status", "--find-renames", ref_name, "--"], repo_path)?;
        let mut files = attach_hunks(parse_name_status(ns.stdout), parse_unified_diff(patch.stdout));
        let known: HashSet<String> = files.iter().map(|f| f.path.clone()).collect();
        files.extend(self.untracked_detail_files(repo_path, &known)?);
        Ok(files)
    }

    fn untracked_detail_files(&self, repo_path: &str, known: &HashSet<String>) -> Result<Vec<GitCommitDetailFile>, GitError> {
        let status = self.status(repo_path.to_string())?;
        Ok(status
            .into_iter()
            .filter(|e| e.is_untracked() && !known.contains(&e.path))
            .map(|e| {
                let d = untracked_file_diff(repo_path, &e.path);
                GitCommitDetailFile { path: d.path, previous_path: None, kind: GitFileChangeKind::Added, hunks: d.hunks }
            })
            .collect())
    }
}

fn attach_hunks(changes: Vec<super::parsers::GitCommitFileChange>, diffs: Vec<FileDiff>) -> Vec<GitCommitDetailFile> {
    let mut by_path: HashMap<String, Vec<FileDiffHunk>> = HashMap::new();
    for d in diffs {
        by_path.entry(d.path).or_insert(d.hunks);
    }
    changes
        .into_iter()
        .map(|c| {
            let hunks = by_path.get(&c.path).cloned().unwrap_or_default();
            GitCommitDetailFile { path: c.path, previous_path: c.previous_path, kind: c.kind, hunks }
        })
        .collect()
}

fn untracked_file_diff(repo_path: &str, path: &str) -> FileDiff {
    use crate::project::files::{FileContent, read_file};
    let (header, lines) = match read_file(Path::new(repo_path), Path::new(path)) {
        Ok(FileContent::Text(text)) => (
            "@@ new untracked file @@",
            text.lines().map(|line| format!("+{line}")).collect(),
        ),
        Ok(FileContent::Binary) => ("@@ untracked binary file @@", Vec::new()),
        _ => ("@@ untracked file, preview unavailable @@", Vec::new()),
    };
    FileDiff {
        path: path.to_owned(),
        hunks: vec![FileDiffHunk { header: header.into(), lines }],
        stage: DiffStage::Untracked,
    }
}

fn line_count(data: &[u8]) -> i64 {
    let newlines = data.iter().filter(|&&b| b == b'\n').count() as i64;
    if data.is_empty() || data.last() == Some(&b'\n') { newlines } else { newlines + 1 }
}

fn indicates_empty_history(stderr: &str) -> bool {
    let l = stderr.to_lowercase();
    l.contains("does not have any commits") || l.contains("bad default revision") || l.contains("unknown revision")
}

fn parse_added_markers(raw: &str) -> Vec<(String, Vec<String>)> {
    raw.split('\u{1e}')
        .filter_map(|record| {
            let mut lines = record.split('\n');
            let sha = lines.next()?.trim().to_string();
            if sha.is_empty() { return None; }
            let added: Vec<String> = lines.filter(|p| is_attribution_marker_path(p)).map(String::from).collect();
            (!added.is_empty()).then_some((sha, added))
        })
        .collect()
}

fn is_attribution_marker_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 4 || parts[0] != ".flotilla" || parts[1] != "sessions" || Uuid::parse_str(parts[2]).is_err() {
        return false;
    }
    let Some(rest) = parts[3].strip_prefix("m-") else { return false; };
    let segs: Vec<&str> = rest.splitn(3, '.').collect();
    segs.len() == 3 && !segs[0].is_empty() && !segs[1].is_empty() && !segs[2].is_empty()
}

fn format_utc_ymdhms(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} +0000", rem / 3600, (rem % 3600) / 60, rem % 60)
}
