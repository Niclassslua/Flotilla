//! Git plumbing for session sharing: build a snapshot commit without touching
//! the sender's branch, index, stash or files; move it through a hidden ref
//! namespace on the remote; and turn it back into a worktree with the
//! sender's uncommitted changes as uncommitted changes.
//!
//! Refs live outside `refs/heads` and `refs/tags`, so GitHub lists them in no
//! branch list or PR, and a plain `git fetch` never downloads them (verified
//! against github.com on 2026-11-06).

use std::collections::HashMap;
use std::path::Path;

use super::{Git, GitError};
use crate::share::package::DIRECTORY;

pub const REMOTE_PREFIX: &str = "refs/flotilla/shares/";
pub const LOCAL_PREFIX: &str = "refs/flotilla/remote-shares/";
const NETWORK_TIMEOUT_MS: u64 = 300_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareSnapshot {
    pub sha: String,
    pub head_commit: String,
    pub has_uncommitted_changes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FetchedShare {
    /// `refs/flotilla/shares/<login>/<slug>-<id>`, the name on the remote.
    pub remote_ref: String,
    /// `refs/flotilla/remote-shares/…`, where `fetch_shares` put it.
    pub local_ref: String,
    pub sha: String,
}

fn failed(stderr: impl Into<String>) -> GitError {
    GitError::CommandFailed { exit_code: 1, stderr: stderr.into() }
}

impl Git {
    fn out(&self, args: &[&str], dir: &str, env: &HashMap<String, String>, stdin: Option<Vec<u8>>) -> Result<String, GitError> {
        let o = self.run_raw_vec(args.iter().map(|s| s.to_string()).collect(), dir, stdin, env.clone())?;
        if o.exit_code == 0 {
            Ok(o.stdout.trim().to_string())
        } else {
            Err(GitError::CommandFailed { exit_code: o.exit_code, stderr: o.stderr })
        }
    }

    /// The snapshot commit; nothing is pushed. A private `GIT_INDEX_FILE`,
    /// seeded from a copy of the real index so `add -A` reuses its stat cache.
    /// The real index, `HEAD` and the working tree are never written.
    /// `files` gets `HEAD` and the dirty state and returns the package files.
    pub fn create_share_snapshot(
        &self,
        worktree: &str,
        message: &str,
        files: impl FnOnce(&str, bool) -> Result<Vec<(String, Vec<u8>)>, String>,
    ) -> Result<ShareSnapshot, GitError> {
        if Path::new(worktree).join(DIRECTORY).exists() {
            return Err(failed("This worktree already contains a .flotilla-share folder. Remove it before sharing."));
        }
        let scratch = std::env::temp_dir().join(format!("flotilla-share-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&scratch).map_err(|e| failed(e.to_string()))?;
        let result = self.snapshot_in(worktree, message, files, &scratch);
        let _ = std::fs::remove_dir_all(&scratch);
        result
    }

    fn snapshot_in(
        &self,
        worktree: &str,
        message: &str,
        files: impl FnOnce(&str, bool) -> Result<Vec<(String, Vec<u8>)>, String>,
        scratch: &Path,
    ) -> Result<ShareSnapshot, GitError> {
        let none = HashMap::new();
        let index = scratch.join("index");
        let env = HashMap::from([("GIT_INDEX_FILE".to_string(), index.to_string_lossy().into_owned())]);
        let head = self.out(&["rev-parse", "HEAD"], worktree, &none, None)?;
        let real_index = self.out(&["rev-parse", "--path-format=absolute", "--git-path", "index"], worktree, &none, None)?;
        if std::fs::copy(&real_index, &index).is_err() {
            self.out(&["read-tree", "HEAD"], worktree, &env, None)?;
        }
        if self.out(&["add", "-A"], worktree, &env, None).is_err() {
            // A copied index can carry extensions (split index) that only make
            // sense beside the real one; start clean from HEAD instead.
            let _ = std::fs::remove_file(&index);
            self.out(&["read-tree", "HEAD"], worktree, &env, None)?;
            self.out(&["add", "-A"], worktree, &env, None)?;
        }
        let worktree_tree = self.out(&["write-tree"], worktree, &env, None)?;
        let head_tree = self.out(&["rev-parse", "HEAD^{tree}"], worktree, &none, None)?;
        let dirty = worktree_tree != head_tree;

        let mut package = files(&head, dirty).map_err(failed)?;
        package.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, data) in package {
            let blob = self.out(&["hash-object", "-w", "--stdin"], worktree, &none, Some(data))?;
            self.out(&["update-index", "--add", "--cacheinfo", &format!("100644,{blob},{path}")], worktree, &env, None)?;
        }
        let tree = self.out(&["write-tree"], worktree, &env, None)?;
        let sha = self.out(&["commit-tree", &tree, "-p", &head, "-m", message], worktree, &none, None)?;
        Ok(ShareSnapshot { sha, head_commit: head, has_uncommitted_changes: dirty })
    }

    /// Force, because re-sharing a session overwrites its one ref.
    pub fn push_share(&self, sha: &str, ref_name: &str, remote: &str, repo: &str) -> Result<(), GitError> {
        let git = self.clone().with_timeout(NETWORK_TIMEOUT_MS);
        git.out(&["push", "--force", remote, &format!("{sha}:{ref_name}")], repo, &HashMap::new(), None).map(drop)
    }

    /// A ref that is already gone counts as deleted.
    pub fn delete_remote_share(&self, ref_name: &str, remote: &str, repo: &str) -> Result<(), GitError> {
        let git = self.clone().with_timeout(NETWORK_TIMEOUT_MS);
        let o = git.run_raw(&["push", remote, "--delete", ref_name], repo, None)?;
        if o.exit_code == 0 || o.stderr.contains("remote ref does not exist") {
            Ok(())
        } else {
            Err(GitError::CommandFailed { exit_code: o.exit_code, stderr: o.stderr })
        }
    }

    /// Mirrors every share on `remote` (a name or a URL) under `LOCAL_PREFIX`,
    /// pruning unshared ones.
    /// ponytail: fetches every share's objects to list them; switch to
    /// `ls-remote` plus per-share fetches once a repository holds dozens.
    pub fn fetch_shares(&self, remote: &str, repo: &str) -> Result<(), GitError> {
        let git = self.clone().with_timeout(NETWORK_TIMEOUT_MS);
        let spec = format!("+{REMOTE_PREFIX}*:{LOCAL_PREFIX}*");
        git.out(&["fetch", "--prune", "--no-tags", remote, &spec], repo, &HashMap::new(), None).map(drop)
    }

    pub fn fetched_shares(&self, repo: &str) -> Result<Vec<FetchedShare>, GitError> {
        let listing = self.out(&["for-each-ref", "--format=%(refname)%09%(objectname)", LOCAL_PREFIX], repo, &HashMap::new(), None)?;
        Ok(listing
            .lines()
            .filter_map(|line| {
                let (local, sha) = line.split_once('\t')?;
                Some(FetchedShare {
                    remote_ref: format!("{REMOTE_PREFIX}{}", local.strip_prefix(LOCAL_PREFIX)?),
                    local_ref: local.into(),
                    sha: sha.into(),
                })
            })
            .collect())
    }

    /// `git show <sha>:<path>`, or `None` when the file isn't there.
    pub fn share_file(&self, path: &str, sha: &str, repo: &str) -> Result<Option<Vec<u8>>, GitError> {
        let o = self.run_raw(&["show", &format!("{sha}:{path}")], repo, None)?;
        Ok((o.exit_code == 0).then(|| o.stdout.into_bytes()))
    }

    /// A repository holding nothing but fetched shares, for reading a share
    /// without the project open.
    pub fn init_bare_share_cache(&self, path: &str) -> Result<(), GitError> {
        std::fs::create_dir_all(path).map_err(|e| failed(e.to_string()))?;
        if Path::new(path).join("HEAD").exists() {
            return Ok(());
        }
        self.out(&["init", "--bare", "--quiet"], path, &HashMap::new(), None).map(drop)
    }

    /// A new worktree on a new `branch` at the sender's `HEAD`, with the
    /// sender's uncommitted state as unstaged changes: `worktree add` (Git LFS
    /// smudges here), `reset --mixed HEAD~1`, then drop the package folder.
    /// Staged-vs-unstaged is not preserved. Rolls back on failure.
    pub fn check_out_share(&self, sha: &str, branch: &str, destination: &str, repo: &str) -> Result<(), GitError> {
        let none = HashMap::new();
        self.out(&["worktree", "add", "-b", branch, destination, sha], repo, &none, None)?;
        let rest = self.out(&["reset", "--quiet", "--mixed", "HEAD~1"], destination, &none, None).and_then(|_| {
            let package = Path::new(destination).join(DIRECTORY);
            match std::fs::remove_dir_all(&package) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e.to_string())),
                _ => Ok(()),
            }
        });
        if rest.is_err() {
            let _ = self.run_raw(&["worktree", "remove", "--force", destination], repo, None);
            let _ = self.run_raw(&["branch", "-D", branch], repo, None);
        }
        rest
    }

    pub fn config_value(&self, key: &str, repo: &str) -> Option<String> {
        self.out(&["config", "--get", key], repo, &HashMap::new(), None).ok().filter(|v| !v.is_empty())
    }

    pub fn named_remote_url(&self, remote: &str, repo: &str) -> Option<String> {
        self.out(&["remote", "get-url", remote], repo, &HashMap::new(), None).ok()
    }

    /// Modified, deleted or untracked (not ignored) files, for the share sheet.
    pub fn uncommitted_file_count(&self, repo: &str) -> u64 {
        self.out(&["status", "--porcelain=v1", "--untracked-files=all"], repo, &HashMap::new(), None)
            .map(|s| s.lines().count() as u64)
            .unwrap_or(0)
    }

    pub fn uses_lfs(&self, repo: &str) -> bool {
        std::fs::read_to_string(Path::new(repo).join(".gitattributes")).is_ok_and(|a| a.contains("filter=lfs"))
    }

    pub fn lfs_installed(&self, repo: &str) -> bool {
        self.run_raw(&["lfs", "version"], repo, None).is_ok_and(|o| o.exit_code == 0)
    }

    /// Submodules with changes the share can't carry (only their gitlink travels).
    pub fn modified_submodules(&self, repo: &str) -> Vec<String> {
        self.out(&["submodule", "status"], repo, &HashMap::new(), None)
            .map(|s| {
                s.lines()
                    .filter_map(|l| l.strip_prefix('+')?.split(' ').nth(1).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn git_env() -> HashMap<String, String> {
        HashMap::from([
            ("GIT_CONFIG_COUNT".into(), "3".into()),
            ("GIT_CONFIG_KEY_0".into(), "core.hooksPath".into()),
            ("GIT_CONFIG_VALUE_0".into(), "/dev/null".into()),
            ("GIT_CONFIG_KEY_1".into(), "user.name".into()),
            ("GIT_CONFIG_VALUE_1".into(), "T".into()),
            ("GIT_CONFIG_KEY_2".into(), "user.email".into()),
            ("GIT_CONFIG_VALUE_2".into(), "t@example.com".into()),
        ])
    }

    fn run(git: &Git, dir: &Path, args: &[&str]) -> String {
        git.out(args, dir.to_str().unwrap(), &HashMap::new(), None).unwrap()
    }

    fn snapshot_state(git: &Git, repo: &Path) -> (String, String, String, Vec<u8>) {
        let index = fs::read(repo.join(".git/index")).unwrap();
        (run(git, repo, &["rev-parse", "HEAD"]), run(git, repo, &["status", "--porcelain"]), run(git, repo, &["stash", "list"]), index)
    }

    /// Sender shares a dirty worktree; nothing of theirs moves. The recipient
    /// fetches, reads the package and checks out the exact working state.
    #[test]
    fn share_round_trip_leaves_sender_untouched() {
        let git = Git::new(None, git_env());
        let root = std::env::temp_dir().join(format!("flotilla-share-git-{}", uuid::Uuid::new_v4()));
        let (remote, alice, bob): (PathBuf, PathBuf, PathBuf) = (root.join("remote.git"), root.join("alice"), root.join("bob"));
        for d in [&remote, &alice] {
            fs::create_dir_all(d).unwrap();
        }
        run(&git, &remote, &["init", "--bare", "-q"]);
        run(&git, &alice, &["init", "-q", "-b", "main"]);
        fs::write(alice.join("a.txt"), "one\n").unwrap();
        fs::write(alice.join(".gitignore"), "ignored.txt\n").unwrap();
        run(&git, &alice, &["add", "-A"]);
        run(&git, &alice, &["commit", "-qm", "init"]);
        run(&git, &alice, &["remote", "add", "origin", remote.to_str().unwrap()]);
        run(&git, &alice, &["push", "-q", "origin", "main"]);
        fs::write(alice.join("a.txt"), "two\n").unwrap();
        fs::write(alice.join("new.txt"), "fresh\n").unwrap();
        fs::write(alice.join("ignored.txt"), "secret\n").unwrap();
        run(&git, &alice, &["add", "new.txt"]);

        let before = snapshot_state(&git, &alice);
        let a = alice.to_str().unwrap();
        let snap = git
            .create_share_snapshot(a, "Flotilla share x", |_, dirty| {
                assert!(dirty);
                Ok(vec![(crate::share::package::MANIFEST_PATH.into(), b"{}".to_vec())])
            })
            .unwrap();
        assert!(snap.has_uncommitted_changes);
        let r = "refs/flotilla/shares/alice/t-x";
        git.push_share(&snap.sha, r, "origin", a).unwrap();
        assert_eq!(snapshot_state(&git, &alice), before);

        run(&git, &root, &["clone", "-q", remote.to_str().unwrap(), bob.to_str().unwrap()]);
        let b = bob.to_str().unwrap();
        git.fetch_shares("origin", b).unwrap();
        let shares = git.fetched_shares(b).unwrap();
        assert_eq!(shares, vec![FetchedShare { remote_ref: r.into(), local_ref: "refs/flotilla/remote-shares/alice/t-x".into(), sha: snap.sha.clone() }]);
        assert_eq!(git.share_file(crate::share::package::MANIFEST_PATH, &snap.sha, b).unwrap(), Some(b"{}".to_vec()));
        assert_eq!(git.share_file("nope", &snap.sha, b).unwrap(), None);

        let dest = root.join("wt");
        git.check_out_share(&snap.sha, "main-bob", dest.to_str().unwrap(), b).unwrap();
        assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "two\n");
        assert_eq!(fs::read_to_string(dest.join("new.txt")).unwrap(), "fresh\n");
        assert!(!dest.join("ignored.txt").exists());
        assert!(!dest.join(DIRECTORY).exists());
        assert_eq!(run(&git, &dest, &["rev-parse", "HEAD"]), snap.head_commit);

        // Branch taken → rollback leaves nothing behind.
        assert!(git.check_out_share(&snap.sha, "main-bob", root.join("wt2").to_str().unwrap(), b).is_err());

        git.delete_remote_share(r, "origin", a).unwrap();
        git.delete_remote_share(r, "origin", a).unwrap();
        git.fetch_shares("origin", b).unwrap();
        assert!(git.fetched_shares(b).unwrap().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn refuses_a_worktree_with_a_package_folder() {
        let dir = std::env::temp_dir().join(format!("flotilla-share-pkg-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join(DIRECTORY)).unwrap();
        assert!(Git::new(None, git_env()).create_share_snapshot(dir.to_str().unwrap(), "m", |_, _| Ok(vec![])).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
