//! GRDB-compatible SQLite migrations (`grdb_migrations`), refusing unknown newer-build migrations.

use super::StoreError;
use rusqlite::{Connection, TransactionBehavior};

/// Exact registration order from Swift `GRDBSessionRepository.migrator` (`v14` before `v13`).
const KNOWN_SESSION_MIGRATIONS: &[&str] = &[
    "v1_createSessionAndProject",
    "v2_addTerminalScrollback",
    "v3_addModelAndEffort",
    "v4_addKanbanAndSessionKanbanFields",
    "v5_addAgentSessionID",
    "v6_addSessionWaitingReason",
    "v7_collapseStatuses",
    "v8_addHandoffOwnership",
    "v9_addHandoffSourceSessionID",
    "v10_addHandoffSourceModelAndEffort",
    "v11_addReviewCommentsAndViewedFiles",
    "v12_addCommitAttribution",
    "v14_sessionStartingMode",
    "v13_scopeAttributionSessionsToRepository",
    "v15_sessionStatusChangedAt",
    "v16_addProjectIcon",
    "v17_addProjectAccentColor",
    "v18_sessionLinkedIssue",
    "v19_sessionSharing",
    "v20_collaborativeProjects",
];

const KNOWN_PERMISSION_MIGRATIONS: &[&str] = &["v1_createPermissionRequest"];

fn read_applied_migrations(conn: &Connection, known: &[&str]) -> Result<Vec<String>, StoreError> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'grdb_migrations'",
        [],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare("SELECT identifier FROM grdb_migrations")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut applied = Vec::new();
    for id in rows {
        let id = id?;
        if !known.contains(&id.as_str()) {
            return Err(StoreError::UnknownMigration { identifier: id });
        }
        applied.push(id);
    }
    Ok(applied)
}

fn attribution_tables_sql(legacy_session_key: bool) -> &'static str {
    if legacy_session_key {
        "CREATE TABLE attribution_session (
            sessionID TEXT PRIMARY KEY,
            projectID TEXT,
            repositoryKey TEXT NOT NULL,
            agent TEXT NOT NULL,
            model TEXT,
            title TEXT NOT NULL,
            prompt TEXT NOT NULL,
            combinedPatchID TEXT,
            createdAt DATETIME NOT NULL
        );
        CREATE INDEX attribution_session_on_repositoryKey ON attribution_session(repositoryKey);
        CREATE TABLE attributed_commit (
            id TEXT PRIMARY KEY,
            sessionID TEXT NOT NULL REFERENCES attribution_session(sessionID) ON DELETE CASCADE,
            repositoryKey TEXT NOT NULL,
            authorEmail TEXT NOT NULL,
            authorTime INTEGER NOT NULL,
            patchID TEXT,
            originalSHA TEXT NOT NULL,
            agent TEXT NOT NULL,
            model TEXT,
            recordedAt DATETIME NOT NULL
        );
        CREATE INDEX attributed_commit_on_sessionID ON attributed_commit(sessionID);
        CREATE INDEX attributed_commit_on_repositoryKey ON attributed_commit(repositoryKey);
        CREATE TABLE attributed_commit_link (
            commitID TEXT NOT NULL REFERENCES attributed_commit(id) ON DELETE CASCADE,
            sha TEXT NOT NULL,
            source TEXT NOT NULL,
            verifiedAt DATETIME NOT NULL,
            PRIMARY KEY (commitID, sha)
        );
        CREATE INDEX attributed_commit_link_on_sha ON attributed_commit_link(sha);"
    } else {
        "CREATE TABLE attribution_session (
            sessionID TEXT NOT NULL,
            projectID TEXT,
            repositoryKey TEXT NOT NULL,
            agent TEXT NOT NULL,
            model TEXT,
            title TEXT NOT NULL,
            prompt TEXT NOT NULL,
            combinedPatchID TEXT,
            createdAt DATETIME NOT NULL,
            PRIMARY KEY (sessionID, repositoryKey)
        );
        CREATE INDEX attribution_session_on_repositoryKey ON attribution_session(repositoryKey);
        CREATE TABLE attributed_commit (
            id TEXT PRIMARY KEY,
            sessionID TEXT NOT NULL,
            repositoryKey TEXT NOT NULL,
            authorEmail TEXT NOT NULL,
            authorTime INTEGER NOT NULL,
            patchID TEXT,
            originalSHA TEXT NOT NULL,
            agent TEXT NOT NULL,
            model TEXT,
            recordedAt DATETIME NOT NULL,
            FOREIGN KEY (sessionID, repositoryKey) REFERENCES attribution_session(sessionID, repositoryKey) ON DELETE CASCADE
        );
        CREATE INDEX attributed_commit_on_sessionID ON attributed_commit(sessionID);
        CREATE INDEX attributed_commit_on_repositoryKey ON attributed_commit(repositoryKey);
        CREATE TABLE attributed_commit_link (
            commitID TEXT NOT NULL REFERENCES attributed_commit(id) ON DELETE CASCADE,
            sha TEXT NOT NULL,
            source TEXT NOT NULL,
            verifiedAt DATETIME NOT NULL,
            PRIMARY KEY (commitID, sha)
        );
        CREATE INDEX attributed_commit_link_on_sha ON attributed_commit_link(sha);"
    }
}

pub fn migrate_session_db(conn: &mut Connection) -> Result<(), StoreError> {
    migrate_session_db_up_to(conn, None)
}

pub fn migrate_session_db_up_to(conn: &mut Connection, stop_after: Option<&str>) -> Result<(), StoreError> {
    let applied = read_applied_migrations(conn, KNOWN_SESSION_MIGRATIONS)?;
    let mut pending: Vec<&str> = Vec::new();
    for &id in KNOWN_SESSION_MIGRATIONS {
        if !applied.iter().any(|a| a == id) {
            pending.push(id);
        }
        if stop_after == Some(id) {
            break;
        }
    }
    if pending.is_empty() {
        return Ok(());
    }

    conn.execute_batch("CREATE TABLE IF NOT EXISTS grdb_migrations (identifier TEXT NOT NULL PRIMARY KEY)")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for id in pending {
        match id {
            "v1_createSessionAndProject" => tx.execute_batch(
                "CREATE TABLE project (id TEXT PRIMARY KEY, name TEXT NOT NULL, rootPath TEXT NOT NULL);
                 CREATE TABLE session (
                    id TEXT PRIMARY KEY, title TEXT NOT NULL, goal TEXT NOT NULL, agent TEXT NOT NULL,
                    projectID TEXT, workingDirectory TEXT NOT NULL, worktreeBranchName TEXT,
                    worktreePath TEXT, worktreeBaseCheckoutPath TEXT, status TEXT NOT NULL,
                    createdAt DATETIME NOT NULL, lastActiveAt DATETIME NOT NULL
                 );"
            )?,
            "v2_addTerminalScrollback" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN terminalScrollback BLOB NOT NULL DEFAULT X'';"
            )?,
            "v3_addModelAndEffort" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN model TEXT; ALTER TABLE session ADD COLUMN effort TEXT;"
            )?,
            "v4_addKanbanAndSessionKanbanFields" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN kanbanColumnID TEXT;
                 ALTER TABLE session ADD COLUMN workflowStage TEXT;
                 CREATE TABLE kanban_board (
                    id TEXT PRIMARY KEY, projectID TEXT, name TEXT NOT NULL, columnMode TEXT NOT NULL,
                    customColumnsJSON TEXT NOT NULL, cardOrderJSON TEXT NOT NULL, updatedAt DATETIME NOT NULL
                 );
                 CREATE TABLE kanban_column (
                    id TEXT PRIMARY KEY, boardID TEXT NOT NULL, title TEXT NOT NULL, \"order\" INTEGER NOT NULL,
                    statusFilter TEXT, agentFilter TEXT, workflowStageFilter TEXT, color TEXT
                 );
                 CREATE INDEX idx_kanban_column_boardID ON kanban_column(boardID);"
            )?,
            "v5_addAgentSessionID" => tx.execute_batch("ALTER TABLE session ADD COLUMN agentSessionID TEXT;")?,
            "v6_addSessionWaitingReason" => tx.execute_batch("ALTER TABLE session ADD COLUMN waitingReason TEXT;")?,
            "v7_collapseStatuses" => tx.execute_batch(
                "UPDATE session SET status = 'readyForReview' WHERE status IN ('idle', 'finished', 'ready');
                 UPDATE kanban_column SET statusFilter = 'readyForReview' WHERE statusFilter = 'ready';
                 UPDATE kanban_column SET statusFilter = NULL WHERE statusFilter IN ('idle', 'finished');"
            )?,
            "v8_addHandoffOwnership" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN nativeTranscriptPath TEXT;
                 ALTER TABLE session ADD COLUMN handoffSourceAgent TEXT;
                 ALTER TABLE session ADD COLUMN handoffSourceTranscriptPath TEXT;
                 ALTER TABLE session ADD COLUMN handoffStartedAt DATETIME;"
            )?,
            "v9_addHandoffSourceSessionID" => tx.execute_batch("ALTER TABLE session ADD COLUMN handoffSourceSessionID TEXT;")?,
            "v10_addHandoffSourceModelAndEffort" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN handoffSourceModel TEXT; ALTER TABLE session ADD COLUMN handoffSourceEffort TEXT;"
            )?,
            "v11_addReviewCommentsAndViewedFiles" => tx.execute_batch(
                "CREATE TABLE review_comment (
                    id TEXT PRIMARY KEY, sessionID TEXT NOT NULL REFERENCES session(id) ON DELETE CASCADE,
                    filePath TEXT NOT NULL, anchorSide TEXT, anchorLine INTEGER, body TEXT NOT NULL,
                    createdAt DATETIME NOT NULL, updatedAt DATETIME NOT NULL, sentAt DATETIME
                 );
                 CREATE INDEX review_comment_on_sessionID ON review_comment(sessionID);
                 CREATE TABLE review_viewed_file (
                    sessionID TEXT NOT NULL REFERENCES session(id) ON DELETE CASCADE,
                    scope TEXT NOT NULL, filePath TEXT NOT NULL, diffFingerprint TEXT NOT NULL,
                    viewedAt DATETIME NOT NULL, PRIMARY KEY (sessionID, scope, filePath)
                 );"
            )?,
            "v12_addCommitAttribution" => tx.execute_batch(attribution_tables_sql(true))?,
            "v14_sessionStartingMode" => tx.execute_batch("ALTER TABLE session ADD COLUMN startingMode TEXT;")?,
            "v13_scopeAttributionSessionsToRepository" => {
                let mut stmt = tx.prepare("PRAGMA table_info(attribution_session)")?;
                let pk_count = stmt.query_map([], |r| r.get::<_, i64>(5))?
                    .filter_map(Result::ok)
                    .filter(|&pk| pk > 0)
                    .count();
                drop(stmt);
                if pk_count == 1 {
                    for table in ["attribution_session", "attributed_commit", "attributed_commit_link"] {
                        tx.execute_batch(&format!("CREATE TEMP TABLE backup_{table} AS SELECT * FROM {table};"))?;
                    }
                    for table in ["attributed_commit_link", "attributed_commit", "attribution_session"] {
                        tx.execute_batch(&format!("DROP TABLE {table};"))?;
                    }
                    tx.execute_batch(attribution_tables_sql(false))?;
                    for table in ["attribution_session", "attributed_commit", "attributed_commit_link"] {
                        tx.execute_batch(&format!("INSERT INTO {table} SELECT * FROM backup_{table}; DROP TABLE backup_{table};"))?;
                    }
                }
            }
            "v15_sessionStatusChangedAt" => tx.execute_batch("ALTER TABLE session ADD COLUMN statusChangedAt DATETIME;")?,
            "v16_addProjectIcon" => tx.execute_batch(
                "ALTER TABLE project ADD COLUMN iconType TEXT;
                 ALTER TABLE project ADD COLUMN iconValue TEXT;
                 ALTER TABLE project ADD COLUMN iconData BLOB;"
            )?,
            "v17_addProjectAccentColor" => tx.execute_batch("ALTER TABLE project ADD COLUMN accentColor TEXT;")?,
            "v18_sessionLinkedIssue" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN linkedIssueNumber INTEGER;
                 ALTER TABLE session ADD COLUMN linkedIssueTitle TEXT;
                 ALTER TABLE session ADD COLUMN linkedIssueURL TEXT;"
            )?,
            "v19_sessionSharing" => tx.execute_batch(
                "ALTER TABLE session ADD COLUMN shareJSON TEXT;
                 ALTER TABLE session ADD COLUMN sharedFromJSON TEXT;"
            )?,
            "v20_collaborativeProjects" => tx.execute_batch(
                "ALTER TABLE project ADD COLUMN isCollaborative BOOLEAN NOT NULL DEFAULT 0;
                 ALTER TABLE session ADD COLUMN sharePromptDismissedPR INTEGER;"
            )?,
            _ => unreachable!(),
        }
        tx.execute("INSERT INTO grdb_migrations (identifier) VALUES (?1)", [id])?;
    }
    tx.commit()?;
    Ok(())
}

pub fn migrate_permissions_db(conn: &mut Connection) -> Result<(), StoreError> {
    let applied = read_applied_migrations(conn, KNOWN_PERMISSION_MIGRATIONS)?;
    if applied.iter().any(|id| id == "v1_createPermissionRequest") {
        return Ok(());
    }
    conn.execute_batch("CREATE TABLE IF NOT EXISTS grdb_migrations (identifier TEXT NOT NULL PRIMARY KEY)")?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE permission_request (
            id INTEGER PRIMARY KEY AUTOINCREMENT, sessionID TEXT NOT NULL, agent TEXT NOT NULL,
            tool TEXT NOT NULL, pattern TEXT NOT NULL, createdAt DATETIME NOT NULL
         );
         CREATE INDEX permission_request_on_pattern ON permission_request(pattern);
         CREATE INDEX permission_request_on_createdAt ON permission_request(createdAt);"
    )?;
    tx.execute("INSERT INTO grdb_migrations (identifier) VALUES ('v1_createPermissionRequest')", [])?;
    tx.commit()?;
    Ok(())
}
