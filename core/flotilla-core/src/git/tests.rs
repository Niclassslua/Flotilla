//! Real-repository tests ported test-for-test from `GitServiceRealRepoTests`
//! plus B3, B7, and B8 regression tests.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

use super::*;
use crate::runtime::locate_executable;

struct TestRepo {
    root: PathBuf,
    repo: PathBuf,
    worktrees: PathBuf,
    git: Git,
}

impl TestRepo {
    fn new() -> Self {
        Self::with_git(None, HashMap::new())
    }

    fn with_git(executable: Option<String>, extra_env: HashMap<String, String>) -> Self {
        let root = std::env::temp_dir().join(format!("flotilla-rust-git-{}", Uuid::new_v4()));
        let repo = root.join("repo");
        let worktrees = root.join("worktrees");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&worktrees).unwrap();

        let mut env = HashMap::from([
            ("GIT_TERMINAL_PROMPT".into(), "0".into()),
            ("GIT_CONFIG_COUNT".into(), "3".into()),
            ("GIT_CONFIG_KEY_0".into(), "core.hooksPath".into()),
            ("GIT_CONFIG_VALUE_0".into(), "/dev/null".into()),
            ("GIT_CONFIG_KEY_1".into(), "user.name".into()),
            ("GIT_CONFIG_VALUE_1".into(), "Flotilla Tests".into()),
            ("GIT_CONFIG_KEY_2".into(), "user.email".into()),
            ("GIT_CONFIG_VALUE_2".into(), "flotilla-tests@example.com".into()),
        ]);
        env.extend(extra_env);
        let git = Git::new(executable, env);

        let tr = Self { root, repo, worktrees, git };
        tr.raw_git(&["init", "-b", "main"]);
        tr.write_repo_file("README.md", "hello\n");
        tr.raw_git(&["add", "README.md"]);
        tr.commit_raw("init");
        tr
    }

    fn repo_str(&self) -> String {
        self.repo.to_string_lossy().into_owned()
    }

    fn wt_str(&self, name: &str) -> String {
        self.worktrees.join(name).to_string_lossy().into_owned()
    }

    fn write_repo_file(&self, rel: &str, content: &str) {
        let p = self.repo.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, content).unwrap();
    }

    fn raw_git(&self, args: &[&str]) -> String {
        let out = self.git.run_checked(args, &self.repo_str()).unwrap();
        out.stdout
    }

    fn commit_raw(&self, msg: &str) {
        self.raw_git(&[
            "-c", "user.name=Flotilla Tests",
            "-c", "user.email=flotilla-tests@example.com",
            "commit", "-m", msg,
        ]);
    }
}

impl Drop for TestRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn current_default_branch_and_working_tree_status() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    assert_eq!(tr.git.current_branch(repo.clone()).unwrap(), "main");

    tr.raw_git(&["switch", "-c", "feature"]);
    assert_eq!(tr.git.default_branch(repo.clone()).unwrap(), "main");
    tr.raw_git(&["switch", "main"]);

    let clean = tr.git.diff_stat(repo.clone()).unwrap();
    assert_eq!(clean, GitDiffStat::default());

    tr.write_repo_file("README.md", "changed\n");
    tr.write_repo_file("NEW.md", "new\n");
    let status = tr.git.status(repo).unwrap();
    let paths: HashSet<_> = status.iter().map(|e| e.path.as_str()).collect();
    assert!(paths.contains("README.md"));
    assert!(paths.contains("NEW.md"));
    assert!(status.iter().find(|e| e.path == "NEW.md").unwrap().is_untracked());
}

#[test]
fn changes_snapshot_retains_staged_unstaged_and_untracked() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.write_repo_file("README.md", "staged\n");
    tr.raw_git(&["add", "README.md"]);
    tr.write_repo_file("README.md", "staged then modified\n");
    tr.write_repo_file("NEW.md", "new file\n");

    let snap = tr.git.changes(repo).unwrap();
    assert_eq!(snap.staged.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), vec!["README.md"]);
    assert_eq!(snap.unstaged.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), vec!["README.md"]);
    assert_eq!(snap.untracked.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), vec!["NEW.md"]);
    assert_eq!(snap.staged[0].stage, DiffStage::Staged);
    assert_eq!(snap.unstaged[0].stage, DiffStage::Unstaged);
    assert_eq!(snap.untracked[0].stage, DiffStage::Untracked);
    assert!(snap.untracked[0].hunks[0].lines.contains(&"+new file".to_string()));
}

#[test]
fn diff_stat_sums_staged_unstaged_and_untracked() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.write_repo_file("README.md", "changed\nmore\n");
    tr.raw_git(&["add", "README.md"]);
    tr.write_repo_file("README.md", "changed\nmore\nextra\n");
    tr.write_repo_file("NEW.md", "one\ntwo\nthree\n");

    let stat = tr.git.diff_stat(repo).unwrap();
    assert_eq!(stat, GitDiffStat { files: 2, additions: 6, deletions: 1 });
}

#[test]
fn changes_compared_and_uncommitted_changes() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.raw_git(&["switch", "-c", "feature"]);
    tr.write_repo_file("Committed.swift", "committed\n");
    tr.raw_git(&["add", "Committed.swift"]);
    tr.commit_raw("Add committed file");

    tr.write_repo_file("README.md", "changed\n");
    tr.write_repo_file("Untracked.swift", "untracked\n");

    let changes = tr.git.changes_compared("main".into(), repo.clone()).unwrap();
    let by_path: HashMap<_, _> = changes.iter().map(|c| (c.path.as_str(), c)).collect();
    assert_eq!(by_path["Committed.swift"].kind, GitFileChangeKind::Added);
    assert_eq!(by_path["README.md"].kind, GitFileChangeKind::Modified);
    assert_eq!(by_path["Untracked.swift"].kind, GitFileChangeKind::Added);

    let uncommitted = tr.git.uncommitted_changes(repo).unwrap();
    let u_paths: HashSet<_> = uncommitted.iter().map(|c| c.path.as_str()).collect();
    assert!(u_paths.contains("README.md"));
    assert!(u_paths.contains("Untracked.swift"));
    assert!(!u_paths.contains("Committed.swift"));
}

#[test]
fn create_checkout_merge_assessment_and_delete_branch() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.git.create_and_checkout_branch("feature".into(), repo.clone()).unwrap();
    assert_eq!(tr.git.current_branch(repo.clone()).unwrap(), "feature");
    assert!(tr.git.is_branch_merged("feature".into(), "main".into(), repo.clone()).unwrap());

    tr.write_repo_file("Feature.swift", "feature\n");
    tr.raw_git(&["add", "Feature.swift"]);
    tr.commit_raw("Feature work");
    assert!(!tr.git.is_branch_merged("feature".into(), "main".into(), repo.clone()).unwrap());

    tr.git.checkout("main".into(), repo.clone()).unwrap();
    tr.git.delete_branch("feature".into(), true, repo.clone()).unwrap();
    assert!(!tr.git.branches(repo).unwrap().iter().any(|b| b.name == "feature"));
}

#[test]
fn create_worktree_lifecycle_and_error_guards() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    let dest = tr.wt_str("feature-x");
    let wt = tr.git.create_worktree(repo.clone(), "feature-x".into(), dest.clone()).unwrap();
    assert_eq!(wt.branch, "feature-x");
    assert!(Path::new(&dest).exists());
    let list = tr.git.list_worktrees(repo.clone()).unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0].is_main_worktree);

    // Duplicate branch -> BranchAlreadyExists
    let err = tr.git.create_worktree(repo.clone(), "feature-x".into(), tr.wt_str("dup")).unwrap_err();
    assert_eq!(err, GitError::BranchAlreadyExists { branch: "feature-x".into() });

    // Path collision with embedded branch slug -> WorktreePathAlreadyExists without creating a branch
    let slug = "flotilla/collision-slug";
    let occupied = tr.worktrees.join(slug);
    fs::create_dir_all(&occupied).unwrap();
    fs::write(occupied.join("file.txt"), "occupied\n").unwrap();
    let err = tr.git.create_worktree(repo.clone(), slug.into(), occupied.to_string_lossy().into()).unwrap_err();
    assert_eq!(err, GitError::WorktreePathAlreadyExists { path: occupied.to_string_lossy().into() });
    assert!(tr.raw_git(&["branch", "--list", slug]).trim().is_empty());

    // A parent that is a file is rejected before Git can create a branch.
    let parent_file = tr.worktrees.join("not-a-dir");
    fs::write(&parent_file, b"").unwrap();
    let err = tr
        .git
        .create_worktree(repo.clone(), "flotilla/orphan".into(), parent_file.join("child").to_string_lossy().into())
        .unwrap_err();
    match err {
        GitError::CommandFailed { exit_code, .. } => assert_eq!(exit_code, 128),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(tr.raw_git(&["branch", "--list", "flotilla/orphan"]).trim().is_empty());

    // Remove worktree cleans up directory and branch
    tr.git.remove_worktree(dest.clone(), repo.clone(), "feature-x".into(), true).unwrap();
    assert!(!Path::new(&dest).exists());
    assert!(tr.raw_git(&["branch", "--list", "feature-x"]).trim().is_empty());
    assert_eq!(tr.git.list_worktrees(repo).unwrap().len(), 1);
}

#[test]
fn failed_worktree_add_keeps_git_exit_code_with_existing_empty_destination_b8() {
    use std::os::unix::fs::PermissionsExt;
    let tr = TestRepo::new();
    let real_git = locate_executable("git".into(), None, None, vec![]).unwrap();
    let wrapper = tr.root.join("git-failed-add");
    fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\n  echo 'simulated hook failure' >&2\n  exit 73\nfi\nexec \"{}\" \"$@\"\n", real_git)).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let git = Git::new(Some(wrapper.to_string_lossy().into_owned()), HashMap::new());
    let destination = tr.wt_str("empty");
    fs::create_dir(&destination).unwrap();
    let error = git.create_worktree(tr.repo_str(), "failed".into(), destination).unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { exit_code: 73, stderr }
        if stderr.contains("simulated hook failure")));
}

#[test]
fn failed_worktree_add_preserves_branch_created_concurrently() {
    use std::os::unix::fs::PermissionsExt;
    let tr = TestRepo::new();
    let real_git = locate_executable("git".into(), None, None, vec![]).unwrap();
    let wrapper = tr.root.join("git-wrapper");
    fs::write(&wrapper, format!("#!/bin/sh\nif [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\n  \"{}\" branch racing\nfi\nexec \"{}\" \"$@\"\n", real_git, real_git)).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let git = Git::new(Some(wrapper.to_string_lossy().into_owned()), HashMap::new());
    assert!(git.create_worktree(tr.repo_str(), "racing".into(), tr.wt_str("racing")).is_err());
    assert_eq!(tr.raw_git(&["branch", "--list", "racing"]).trim(), "racing");
}

#[test]
fn create_worktree_localized_git_does_not_delete_preexisting_branch_b3() {
    let git_exe = ["/opt/homebrew/bin/git", "/usr/bin/git"]
        .into_iter()
        .find_map(|p| locate_executable(p.into(), None, None, vec![]));
    let tr = TestRepo::with_git(
        git_exe,
        HashMap::from([("LC_ALL".into(), "de_DE.UTF-8".into()), ("LANGUAGE".into(), "de_DE:de".into())]),
    );
    let repo = tr.repo_str();
    tr.raw_git(&["branch", "existing"]);

    let err = tr.git.create_worktree(repo.clone(), "existing".into(), tr.wt_str("wt")).unwrap_err();
    assert_eq!(err, GitError::BranchAlreadyExists { branch: "existing".into() });
    assert_eq!(tr.raw_git(&["branch", "--list", "existing"]).trim(), "existing");
}

#[test]
fn remove_worktree_safety_guards_dirty_stale_and_trash_sweep_b7() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();

    // Stale (already deleted on disk)
    let stale = tr.wt_str("stale");
    tr.git.create_worktree(repo.clone(), "stale".into(), stale.clone()).unwrap();
    fs::remove_dir_all(&stale).unwrap();
    tr.git.remove_worktree(stale, repo.clone(), "stale".into(), true).unwrap();
    assert_eq!(tr.git.list_worktrees(repo.clone()).unwrap().len(), 1);

    // Dirty with untracked/ignored files
    let dirty = tr.wt_str("dirty");
    tr.git.create_worktree(repo.clone(), "dirty".into(), dirty.clone()).unwrap();
    let build = Path::new(&dirty).join("build/DerivedData");
    fs::create_dir_all(&build).unwrap();
    for i in 0..50 {
        fs::write(build.join(format!("{i}.o")), b"x").unwrap();
    }
    fs::write(Path::new(&dirty).join(".gitignore"), "build/\n").unwrap();
    tr.git.remove_worktree(dirty.clone(), repo.clone(), "dirty".into(), true).unwrap();
    assert!(!Path::new(&dirty).exists());
    assert_eq!(tr.git.list_worktrees(repo.clone()).unwrap().len(), 1);

    // Locked worktree refused
    let locked = tr.wt_str("locked");
    tr.git.create_worktree(repo.clone(), "locked".into(), locked.clone()).unwrap();
    tr.raw_git(&["worktree", "lock", "--reason", "in use", &locked]);
    let err = tr.git.remove_worktree(locked.clone(), repo.clone(), "locked".into(), true).unwrap_err();
    assert!(matches!(err, GitError::CommandFailed { .. }));
    assert!(Path::new(&locked).exists());
    tr.raw_git(&["worktree", "unlock", &locked]);
    tr.git.remove_worktree(locked, repo.clone(), "locked".into(), true).unwrap();

    // Main worktree, root, ancestor, and unowned directory refused
    assert_eq!(
        tr.git.remove_worktree(repo.clone(), repo.clone(), "main".into(), false).unwrap_err(),
        GitError::CannotRemoveMainWorktree { path: repo.clone() }
    );
    assert_eq!(
        tr.git.remove_worktree("/".into(), repo.clone(), "main".into(), false).unwrap_err(),
        GitError::InvalidWorktreePath { path: "/".into() }
    );
    let ancestor = tr.root.to_string_lossy().into_owned();
    assert_eq!(
        tr.git.remove_worktree(ancestor.clone(), repo.clone(), "main".into(), false).unwrap_err(),
        GitError::CannotRemoveMainWorktree { path: ancestor }
    );
    let unowned = tr.wt_str("unowned");
    fs::create_dir_all(&unowned).unwrap();
    assert_eq!(
        tr.git.remove_worktree(unowned.clone(), repo.clone(), "u".into(), false).unwrap_err(),
        GitError::NotAWorktree { path: unowned.clone() }
    );
    assert!(Path::new(&unowned).exists());

    // B7: leftover trash folder is swept synchronously
    let leftover = tr.worktrees.join(".flotilla-trash/stale-entry");
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("file.txt"), "leftover").unwrap();
    fs::write(tr.worktrees.join(".flotilla-trash/.flotilla-owned"), "Flotilla worktree trash").unwrap();
    sweep_worktree_trash_sync(&tr.worktrees);
    assert!(!tr.worktrees.join(".flotilla-trash").exists());
    fs::create_dir_all(&leftover).unwrap();
    sweep_worktree_trash_sync(&tr.worktrees);
    assert!(leftover.exists(), "unowned trash directory must survive");
}

#[test]
fn unstage_rename_by_destination_keeps_the_move_and_unrelated_index_entries() {
    let tr = TestRepo::with_git(None, HashMap::from([("GIT_LITERAL_PATHSPECS".into(), "1".into())]));
    let repo = tr.repo_str();
    let destination = "new name.md";
    tr.raw_git(&["config", "diff.renames", "false"]);
    tr.raw_git(&["mv", "README.md", destination]);
    tr.write_repo_file("unrelated.txt", "keep staged\n");
    tr.raw_git(&["add", "unrelated.txt"]);
    assert_eq!(
        tr.raw_git(&["diff", "--cached", "--name-status", "-M"]),
        "R100\tREADME.md\tnew name.md\nA\tunrelated.txt\n"
    );

    tr.git.unstage(vec![destination.into()], repo).unwrap();

    assert_eq!(tr.raw_git(&["diff", "--cached", "--name-only"]), "unrelated.txt\n");
    assert_eq!(tr.raw_git(&["diff", "--name-only"]), "README.md\n");
    assert!(!tr.repo.join("README.md").exists());
    assert_eq!(fs::read_to_string(tr.repo.join(destination)).unwrap(), "hello\n");
}

#[test]
fn unstage_before_first_commit_preserves_worktree_edits_and_other_staged_files() {
    let tr = TestRepo::new();
    let initial = tr.worktrees.join("initial");
    fs::create_dir(&initial).unwrap();
    let repo = initial.to_string_lossy().into_owned();
    tr.git.run_checked(&["init", "-b", "main"], &repo).unwrap();
    let draft = initial.join("draft.txt");
    fs::write(&draft, "initial draft\n").unwrap();
    fs::write(initial.join("keep.txt"), "keep staged\n").unwrap();
    tr.git.stage(vec!["draft.txt".into(), "keep.txt".into()], repo.clone()).unwrap();
    assert_eq!(
        tr.git.run_checked(&["ls-files"], &repo).unwrap().stdout,
        "draft.txt\nkeep.txt\n"
    );
    fs::write(&draft, "updated draft\n").unwrap();

    tr.git.unstage(vec!["draft.txt".into()], repo.clone()).unwrap();

    assert_eq!(tr.git.run_checked(&["ls-files"], &repo).unwrap().stdout, "keep.txt\n");
    assert_eq!(fs::read_to_string(draft).unwrap(), "updated draft\n");
    assert_eq!(
        tr.git.run_checked(&["show", ":keep.txt"], &repo).unwrap().stdout,
        "keep staged\n"
    );
}

#[test]
fn discarding_one_file_keeps_its_staged_edits_and_rechecks_the_file_kind() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.write_repo_file("README.md", "staged edit\n");
    tr.git.stage(vec!["README.md".into()], repo.clone()).unwrap();
    tr.write_repo_file("README.md", "unstaged edit\n");
    fs::create_dir(tr.repo.join("scratch")).unwrap();
    tr.write_repo_file("scratch/[temp].txt", "delete me\n");
    tr.write_repo_file("scratch/t.txt", "keep me\n");

    assert!(tr.git.discard_file("README.md".into(), repo.clone(), true).is_err());
    assert_eq!(fs::read_to_string(tr.repo.join("README.md")).unwrap(), "unstaged edit\n");
    tr.git.discard_file("README.md".into(), repo.clone(), false).unwrap();
    assert_eq!(fs::read_to_string(tr.repo.join("README.md")).unwrap(), "staged edit\n");
    let status = tr.git.status(repo.clone()).unwrap();
    let readme = status.iter().find(|row| row.path == "README.md").unwrap();
    assert_eq!((readme.index_status.as_str(), readme.worktree_status.as_str()), ("M", " "));
    assert!(tr.git.changes(repo.clone()).unwrap().status.iter().any(|entry| entry.path == "scratch/[temp].txt"));
    tr.git.discard_file("scratch/[temp].txt".into(), repo, true).unwrap();
    assert!(!tr.repo.join("scratch/[temp].txt").exists());
    assert_eq!(fs::read_to_string(tr.repo.join("scratch/t.txt")).unwrap(), "keep me\n");
}

#[test]
fn stage_unstage_discard_commit_push_and_fetch() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.write_repo_file("README.md", "changed\n");
    tr.git.stage(vec!["README.md".into()], repo.clone()).unwrap();
    assert_eq!(tr.git.status(repo.clone()).unwrap()[0].index_status, "M");

    tr.git.unstage(vec!["README.md".into()], repo.clone()).unwrap();
    let s = &tr.git.status(repo.clone()).unwrap()[0];
    assert_eq!((s.index_status.as_str(), s.worktree_status.as_str()), (" ", "M"));

    tr.git.discard(vec!["README.md".into()], repo.clone()).unwrap();
    assert_eq!(fs::read_to_string(tr.repo.join("README.md")).unwrap(), "hello\n");

    tr.write_repo_file("NEW.md", "new\n");
    tr.git.discard(vec!["NEW.md".into()], repo.clone()).unwrap();
    assert!(!tr.repo.join("NEW.md").exists());

    tr.write_repo_file("README.md", "changed\n");
    tr.git.stage(vec!["README.md".into()], repo.clone()).unwrap();
    let env = HashMap::from([("GIT_AUTHOR_NAME".into(), "Flotilla".into()), ("GIT_AUTHOR_EMAIL".into(), "f@e.com".into()), ("GIT_COMMITTER_NAME".into(), "Flotilla".into()), ("GIT_COMMITTER_EMAIL".into(), "f@e.com".into())]);
    tr.git.commit("Update README".into(), repo.clone(), env.clone()).unwrap();
    assert_eq!(tr.git.commit("empty".into(), repo.clone(), env).unwrap_err(), GitError::NothingToCommit);

    // Push without remote -> NoRemoteConfigured
    assert_eq!(tr.git.push("main".into(), repo.clone()).unwrap_err(), GitError::NoRemoteConfigured);

    let bare = tr.worktrees.join("origin.git");
    tr.git.run_checked(&["init", "--bare", bare.to_str().unwrap()], tr.worktrees.to_str().unwrap()).unwrap();
    tr.raw_git(&["remote", "add", "origin", bare.to_str().unwrap()]);
    assert!(tr.git.unpushed_shas(repo.clone(), None).unwrap().is_empty());

    tr.git.push("main".into(), repo.clone()).unwrap();
    assert!(tr.git.unpushed_shas(repo.clone(), None).unwrap().is_empty());
    tr.write_repo_file("local.txt", "local\n");
    tr.raw_git(&["add", "local.txt"]);
    tr.commit_raw("local commit");
    assert_eq!(tr.git.unpushed_shas(repo.clone(), None).unwrap().len(), 1);
    tr.git.push("main".into(), repo.clone()).unwrap();
    tr.git.fetch(repo.clone()).unwrap();
    assert_eq!(tr.git.remote_url(repo).unwrap(), Some(bare.to_string_lossy().into_owned()));
}

#[test]
fn log_commit_detail_branches_patch_id_and_common_dir() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();
    tr.write_repo_file("a.txt", "one\ntwo\n");
    tr.raw_git(&["add", "a.txt"]);
    tr.commit_raw("feat: add a");
    tr.raw_git(&["mv", "README.md", "READTHIS.md"]);
    tr.commit_raw("chore: rename readme");

    let commits = tr.git.log(repo.clone(), None, 0, 10).unwrap();
    assert_eq!(commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), vec!["chore: rename readme", "feat: add a", "init"]);

    let detail = tr.git.commit_detail(commits[0].sha.clone(), repo.clone()).unwrap();
    assert_eq!(detail.files.len(), 1);
    assert_eq!(detail.files[0].kind, GitFileChangeKind::Renamed);
    assert_eq!(detail.files[0].path, "READTHIS.md");
    assert_eq!(detail.files[0].previous_path.as_deref(), Some("README.md"));

    // Empty repo returns empty log
    let empty = tr.worktrees.join("empty");
    fs::create_dir_all(&empty).unwrap();
    tr.git.run_checked(&["init", "-b", "main", empty.to_str().unwrap()], tr.worktrees.to_str().unwrap()).unwrap();
    assert!(tr.git.log(empty.to_string_lossy().into(), None, 0, 10).unwrap().is_empty());

    // Commits on branch
    tr.raw_git(&["checkout", "-b", "feat/agent-work"]);
    tr.write_repo_file("w.txt", "w\n");
    tr.raw_git(&["add", "w.txt"]);
    tr.commit_raw("agent: work");
    assert_eq!(tr.git.commits_on_branch("feat/agent-work".into(), "main".into(), repo.clone()).unwrap().len(), 1);
    assert!(tr.git.commits_on_branch("missing".into(), "main".into(), repo.clone()).unwrap().is_empty());

    // Patch ID and common git directory
    let tip = commits[1].sha.clone();
    assert!(tr.git.patch_id_of_commit(tip.clone(), repo.clone()).unwrap().is_some());
    assert!(tr.git.patch_id_range(None, tip, repo.clone()).unwrap().is_some());
    assert!(tr.git.common_git_directory(repo.clone()).unwrap().is_some());

    // Non-ASCII & spaced status
    tr.write_repo_file("a file with spaces.txt", "1\n");
    tr.write_repo_file("✓_check.txt", "2\n");
    let status = tr.git.status(repo).unwrap();
    let paths: HashSet<_> = status.into_iter().map(|e| e.path).collect();
    assert!(paths.contains("a file with spaces.txt"));
    assert!(paths.contains("✓_check.txt"));
}

#[test]
fn branch_ahead_behind_merge_and_log_all() {
    let tr = TestRepo::new();
    let repo = tr.repo_str();

    tr.git
        .create_and_checkout_branch("feature/auth".into(), repo.clone())
        .unwrap();
    tr.write_repo_file("auth.txt", "token\n");
    tr.raw_git(&["add", "auth.txt"]);
    tr.commit_raw("feat: add auth");

    tr.git.checkout("main".into(), repo.clone()).unwrap();
    tr.write_repo_file("main.txt", "main\n");
    tr.raw_git(&["add", "main.txt"]);
    tr.commit_raw("chore: main update");

    let counts = tr
        .git
        .branch_ahead_behind("feature/auth".into(), Some("main".into()), repo.clone())
        .unwrap()
        .expect("ahead/behind against main");
    assert_eq!(counts, GitAheadBehind { ahead: 1, behind: 1 });

    // No upstream configured returns Ok(None)
    assert_eq!(
        tr.git
            .branch_ahead_behind("feature/auth".into(), None, repo.clone())
            .unwrap(),
        None
    );

    // log_all includes commits from both main and feature/auth
    let all = tr.git.log_all(repo.clone(), 0, 20).unwrap();
    let subjects: Vec<_> = all.iter().map(|c| c.subject.as_str()).collect();
    assert!(subjects.contains(&"feat: add auth"));
    assert!(subjects.contains(&"chore: main update"));

    // log_graph pages continue the same all-branches order without gaps or repeats
    let shas = |skip, max| -> Vec<String> {
        tr.git.log_graph(repo.clone(), skip, max).unwrap().into_iter().map(|c| c.sha).collect()
    };
    assert_eq!(shas(0, 20).len(), 3);
    assert_eq!([shas(0, 2), shas(2, 2)].concat(), shas(0, 20));
    assert!(shas(3, 2).is_empty());

    // merge_branch integrates feature/auth into main
    tr.git.merge_branch("feature/auth".into(), repo.clone()).unwrap();
    assert!(tr
        .git
        .is_branch_merged("feature/auth".into(), "main".into(), repo)
        .unwrap());
}
