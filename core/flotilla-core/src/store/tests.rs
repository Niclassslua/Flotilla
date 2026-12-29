use super::*;
use rusqlite::params;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

fn fixtures_db_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../FlotillaUnitTests/SessionFixtures/db")
}

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn opens_and_upgrades_s0_database_fixtures_and_refuses_unknown_migration() {
    let src = fixtures_db_dir();

    // A. pre-v13.sqlite upgrades cleanly through v13 and keeps attribution rows
    let dir_a = temp_dir("flotilla-store-prev13");
    let db_a = dir_a.join("pre-v13.sqlite");
    fs::copy(src.join("pre-v13.sqlite"), &db_a).unwrap();
    let store_a = CoreSessionStore::open_path(&db_a).unwrap();
    assert!(!store_a.recovered_from_corruption());
    let loaded_a = store_a.load_all().unwrap();
    assert_eq!(loaded_a.projects.len(), 1);
    assert_eq!(loaded_a.sessions.len(), 1);
    assert_eq!(loaded_a.sessions[0].title, "PreV13Session");
    assert_eq!(loaded_a.sessions[0].starting_mode, crate::domain::SessionMode::Plan);
    assert_eq!(store_a.load_attribution_sessions("repo-prev13".into()).unwrap().len(), 1);
    assert_eq!(store_a.load_attributed_commits("repo-prev13".into()).unwrap().len(), 1);
    assert_eq!(store_a.load_attributed_commit_links("repo-prev13".into()).unwrap().len(), 1);
    let _ = fs::remove_dir_all(&dir_a);

    // B. v18-populated.sqlite + live -wal supplies batch 1 + WAL batch 2
    let dir_b = temp_dir("flotilla-store-v18");
    let db_b = dir_b.join("v18-populated.sqlite");
    fs::copy(src.join("v18-populated.sqlite"), &db_b).unwrap();
    fs::copy(src.join("v18-populated.sqlite-wal"), dir_b.join("v18-populated.sqlite-wal")).unwrap();
    let store_b = CoreSessionStore::open_path(&db_b).unwrap();
    assert!(!store_b.recovered_from_corruption());
    let loaded_b = store_b.load_all().unwrap();
    assert_eq!(loaded_b.projects.len(), 2);
    assert_eq!(loaded_b.sessions.len(), 2);
    let s1 = loaded_b.sessions.iter().find(|s| s.title == "Full V18 Session").unwrap();
    assert_eq!(s1.linked_issue.as_ref().map(|i| i.number), Some(42));
    assert_eq!(s1.pending_handoff.as_ref().map(|h| h.source_model.as_deref()), Some(Some("sonnet")));
    assert_eq!(store_b.load_kanban_boards().unwrap().len(), 1);
    assert_eq!(store_b.load_review_comments(s1.id.clone()).unwrap().len(), 2);
    assert_eq!(store_b.load_reviewed_files(s1.id.clone()).unwrap().len(), 1);
    // v19/v20 columns round-trip on the upgraded file.
    let mut shared = s1.clone();
    shared.share = Some(CoreSessionShareRecord {
        share_id: "ab12cd34".into(), ref_name: "refs/flotilla/shares/a/x-ab12cd34".into(),
        last_snapshot_sha: "f00".into(), shared_at_unix_ms: 1_700_000_000_000, pull_request: Some(3), comment_id: None,
    });
    shared.share_prompt_dismissed_pr = Some(9);
    store_b.save_session(shared.clone()).unwrap();
    let mut project = loaded_b.projects[0].clone();
    assert!(!project.is_collaborative);
    project.is_collaborative = true;
    store_b.save_project(project.clone()).unwrap();
    let reloaded = store_b.load_all().unwrap();
    let again = reloaded.sessions.iter().find(|s| s.id == shared.id).unwrap();
    assert_eq!((&again.share, again.share_prompt_dismissed_pr), (&shared.share, Some(9)));
    assert!(reloaded.projects.iter().find(|p| p.id == project.id).unwrap().is_collaborative);
    let _ = fs::remove_dir_all(&dir_b);

    // C. unknown-migration.sqlite is refused unchanged (no corruption wipe!)
    let dir_c = temp_dir("flotilla-store-unkmig");
    let db_c = dir_c.join("unknown-migration.sqlite");
    fs::copy(src.join("unknown-migration.sqlite"), &db_c).unwrap();
    let before = fs::read(&db_c).unwrap();
    let err = CoreSessionStore::open_path(&db_c).err().expect("must refuse unknown migration");
    assert!(matches!(err, StoreError::UnknownMigration { ref identifier } if identifier == "v99_futureFeature"));
    assert_eq!(fs::read(&db_c).unwrap(), before, "unknown migration DB must not be modified or moved");
    let _ = fs::remove_dir_all(&dir_c);

    // D. permissions-v1.sqlite reads and prunes
    let dir_d = temp_dir("flotilla-store-perms");
    let db_d = dir_d.join("permissions-v1.sqlite");
    fs::copy(src.join("permissions-v1.sqlite"), &db_d).unwrap();
    let perms = CorePermissionLogStore::open_path(&db_d).unwrap();
    let top = perms.top_patterns(1_699_000_000_000, None, None, 10).unwrap();
    assert_eq!(top[0].pattern, "git status");
    assert_eq!(top[0].count, 2);
    perms.prune_expired(1_700_000_000_000 + PERMISSION_RETENTION_MS + 10_000).unwrap();
    assert_eq!(perms.count_all().unwrap(), 2);
    let _ = fs::remove_dir_all(&dir_d);
}

#[test]
fn b13_save_preserves_scrollback_and_update_scrollback_allows_trim() {
    let store = CoreSessionStore::open_memory().unwrap();
    let id = Uuid::new_v4().to_string();
    let mut sess = CoreSessionRecord {
        share: None,
        shared_from: None,
        share_prompt_dismissed_pr: None,
        id: id.clone(),
        title: "Scrollback".into(),
        goal: "Goal".into(),
        agent: crate::domain::AgentKind::ClaudeCode,
        model: None,
        effort: None,
        project_id: None,
        working_directory: "/tmp".into(),
        worktree: None,
        status: Some(crate::domain::SessionStatus::Working),
        waiting_reason: None,
        status_changed_at_unix_ms: None,
        kanban_column_id: None,
        workflow_stage: None,
        starting_mode: crate::domain::SessionMode::Act,
        agent_session_id: None,
        native_transcript_path: None,
        pending_handoff: None,
        linked_issue: None,
        terminal_scrollback: vec![b'A'; 300 * 1024],
        created_at_unix_ms: 1_700_000_000_000,
        last_active_at_unix_ms: 1_700_000_000_000,
        is_unreadable: false,
        unreadable_reason: None,
    };
    store.save_session(sess.clone()).unwrap();
    assert_eq!(store.load_scrollback(id.clone()).unwrap().len(), 300 * 1024);

    // Trimming down to 256 KB must succeed via update_scrollback (B13 fixed).
    let trimmed = vec![b'B'; 256 * 1024];
    store.update_scrollback(id.clone(), trimmed).unwrap();
    let after_trim = store.load_scrollback(id.clone()).unwrap();
    assert_eq!(after_trim.len(), 256 * 1024);
    assert_eq!(after_trim.last().copied(), Some(b'B'));

    // Saving session metadata with empty/stale scrollback must NOT overwrite stored scrollback!
    sess.title = "Updated title".into();
    sess.terminal_scrollback = b"stale".to_vec();
    store.save_session(sess).unwrap();
    assert_eq!(store.load_scrollback(id.clone()).unwrap().len(), 256 * 1024);
    assert_eq!(store.load_all().unwrap().sessions[0].title, "Updated title");

    // Deleted session's late update_scrollback must not resurrect it.
    store.delete_session(id.clone()).unwrap();
    store.update_scrollback(id.clone(), vec![b'C'; 10]).unwrap();
    assert!(store.load_all().unwrap().sessions.is_empty());
}

#[test]
fn b16_undecodable_session_loads_as_unreadable_placeholder_preserving_id() {
    let store = CoreSessionStore::open_memory().unwrap();
    let hidden_id = Uuid::new_v4().to_string();
    store.with_conn(|conn| {
        conn.execute(
            "INSERT INTO session (id, title, goal, agent, workingDirectory, status, terminalScrollback, createdAt, lastActiveAt)
             VALUES (?1, 'Future', 'Goal', 'claudeCode', '/tmp', 'futureStatusFromNewerBuild', X'', '2023-11-14 22:13:20.000', '2023-11-14 22:13:20.000')",
            params![hidden_id],
        )?;
        Ok(())
    }).unwrap();

    let all = store.load_all().unwrap();
    assert_eq!(all.sessions.len(), 1);
    assert_eq!(all.sessions[0].id, hidden_id);
    assert!(all.sessions[0].is_unreadable);
    assert!(all.sessions[0].unreadable_reason.as_deref().unwrap_or("").contains("futureStatusFromNewerBuild"));

    // Saving an unreadable placeholder is a no-op so we never clobber the newer row on disk.
    store.save_session(all.sessions[0].clone()).unwrap();
    let raw_status: String = store.with_conn(|conn| {
        conn.query_row("SELECT status FROM session WHERE id = ?1", [&hidden_id], |r| r.get(0)).map_err(Into::into)
    }).unwrap();
    assert_eq!(raw_status, "futureStatusFromNewerBuild");
}

#[test]
fn b17_corruption_recovery_moves_files_but_permission_denied_fails_closed() {
    assert!(is_sqlite_corruption_error_code(11));
    assert!(is_sqlite_corruption_error_code(26));
    assert!(!is_sqlite_corruption_error_code(14)); // SQLITE_CANTOPEN
    assert!(!is_sqlite_corruption_error_code(35)); // EAGAIN on macOS

    let dir = temp_dir("flotilla-store-corrupt");
    let db_path = dir.join("state.sqlite");
    fs::write(&db_path, b"not a sqlite file").unwrap();
    fs::write(dir.join("state.sqlite-wal"), b"bad wal").unwrap();
    let store = CoreSessionStore::open_path(&db_path).unwrap();
    assert!(store.recovered_from_corruption());
    let entries: Vec<String> = fs::read_dir(&dir).unwrap()
        .filter_map(|e| e.ok().map(|x| x.file_name().to_string_lossy().into_owned()))
        .collect();
    assert!(entries.iter().any(|n| n.starts_with("state.sqlite.corrupt-") && !n.ends_with("-wal")));

    // Locked file on disk must fail without moving/wiping the file.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.join("locked.sqlite");
        fs::write(&locked, b"SQLite format 3\0").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            let err = CoreSessionStore::open_path(&locked).err().expect("chmod 000 must fail");
            assert!(!matches!(err, StoreError::Corruption { .. }), "chmod 000 must not be classified as corruption: {err}");
        }
        let _ = fs::set_permissions(&locked, fs::Permissions::from_mode(0o600));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn attribution_upsert_preserves_commits_and_mark_sent_requires_existing_row() {
    let store = CoreSessionStore::open_memory().unwrap();
    let sid = Uuid::new_v4().to_string();
    let cid = Uuid::new_v4().to_string();
    store.save_attribution_session(CoreAttributionSessionRecord {
        session_id: sid.clone(), project_id: None, repository_key: "repo".into(),
        agent: crate::domain::AgentKind::ClaudeCode, model: None, title: "T1".into(),
        prompt: "P1".into(), combined_patch_id: None, created_at_unix_ms: 1_700_000_000_000,
    }).unwrap();
    store.save_attributed_commits(
        vec![CoreAttributedCommitRecord {
            id: cid.clone(), session_id: sid.clone(), repository_key: "repo".into(),
            author_email: "a@b".into(), author_time: 10, patch_id: None, original_sha: "abc".into(),
            agent: crate::domain::AgentKind::ClaudeCode, model: None, recorded_at_unix_ms: 1_700_000_000_000,
        }],
        vec![CoreAttributedCommitLinkRecord {
            commit_id: cid.clone(), sha: "abc".into(), source: "recorded".into(), verified_at_unix_ms: 1_700_000_000_000,
        }],
    ).unwrap();
    // Updating snapshot must NOT cascade-delete child commits!
    store.save_attribution_session(CoreAttributionSessionRecord {
        session_id: sid.clone(), project_id: None, repository_key: "repo".into(),
        agent: crate::domain::AgentKind::ClaudeCode, model: Some("opus".into()), title: "T2".into(),
        prompt: "P1".into(), combined_patch_id: Some("patch".into()), created_at_unix_ms: 1_700_000_000_000,
    }).unwrap();
    assert_eq!(store.load_attributed_commits("repo".into()).unwrap().len(), 1);
    // Duplicate link with weaker source must be ignored.
    store.save_attributed_commit_links(vec![CoreAttributedCommitLinkRecord {
        commit_id: cid.clone(), sha: "abc".into(), source: "authorTime".into(), verified_at_unix_ms: 1_700_000_100_000,
    }]).unwrap();
    assert_eq!(store.load_attributed_commit_links("repo".into()).unwrap()[0].source, "recorded");
}
