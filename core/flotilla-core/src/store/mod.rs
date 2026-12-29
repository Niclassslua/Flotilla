//! Persistent SQLite storage (`flotilla.sqlite` and `permissions.sqlite`) via `rusqlite`.

pub mod migrations;
pub mod permissions;
pub mod records;

#[cfg(test)]
mod tests;

use migrations::{migrate_permissions_db, migrate_session_db};
pub use permissions::{CorePermissionLogStore, CorePermissionPatternCount, PERMISSION_RETENTION_MS};
use records::*;
pub use records::{
    CoreAttributedCommitLinkRecord, CoreAttributedCommitRecord, CoreAttributionSessionRecord,
    CoreIssueLinkRecord, CoreKanbanBoardRecord, CoreKanbanColumnRecord, CorePendingHandoffRecord,
    CoreProjectIcon, CoreProjectRecord, CoreReviewCommentRecord, CoreReviewedFileRecord,
    CoreSessionRecord, CoreSessionShareRecord, CoreShareOriginRecord, CoreWorktreeRecord, StoreLoadAllResult,
};
use rusqlite::{params, types::ValueRef, Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum StoreError {
    Corruption { message: String },
    UnknownMigration { identifier: String },
    Sqlite { code: i32, message: String },
    InvalidData { message: String },
    CommentNotFound { id: String },
    Io { message: String },
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corruption { message } => write!(f, "Database is corrupted: {message}"),
            Self::UnknownMigration { identifier } => {
                write!(f, "Database was written by a newer version of Flotilla (unknown migration '{identifier}').")
            }
            Self::Sqlite { code, message } => write!(f, "SQLite error ({code}): {message}"),
            Self::InvalidData { message } => write!(f, "Invalid stored data: {message}"),
            Self::CommentNotFound { id } => write!(f, "Review comment {id} no longer exists."),
            Self::Io { message } => write!(f, "Storage I/O failed: {message}"),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(err: rusqlite::Error) -> Self {
        match &err {
            rusqlite::Error::SqliteFailure(ffi, msg) if matches!(ffi.code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                StoreError::Corruption { message: msg.clone().unwrap_or_else(|| err.to_string()) }
            }
            rusqlite::Error::SqliteFailure(ffi, msg) => StoreError::Sqlite {
                code: ffi.extended_code,
                message: msg.clone().unwrap_or_else(|| err.to_string()),
            },
            _ => StoreError::InvalidData { message: err.to_string() },
        }
    }
}

impl From<std::io::Error> for StoreError {
    fn from(err: std::io::Error) -> Self {
        StoreError::Io { message: err.to_string() }
    }
}

/// B17: Only SQLite's `SQLITE_CORRUPT` (11) and `SQLITE_NOTADB` (26) trigger
/// corruption recovery — never POSIX/IO errors or arbitrary error messages.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn is_sqlite_corruption_error_code(code: i32) -> bool {
    matches!(code, 11 | 26)
}

pub fn unix_ms_to_sqlite(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    let (y, m, d) = crate::transcript::civil_from_days(days);
    let (hh, mm, ss) = (day_secs / 3600, (day_secs % 3600) / 60, day_secs % 60);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02}.{millis:03}")
}

pub fn sqlite_to_unix_ms(val: ValueRef<'_>) -> rusqlite::Result<i64> {
    match val {
        ValueRef::Integer(i) => Ok(i * 1000),
        ValueRef::Real(f) => Ok((f * 1000.0).round() as i64),
        ValueRef::Text(bytes) => {
            let s = std::str::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery)?;
            parse_sqlite_timestamp(s).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, format!("Bad timestamp: {s}").into())
            })
        }
        _ => Err(rusqlite::Error::InvalidColumnType(0, "timestamp".into(), val.data_type())),
    }
}

fn parse_sqlite_timestamp(s: &str) -> Option<i64> {
    if let Some(sys) = crate::transcript::parse_iso8601(s) {
        let secs = sys.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        return Some((secs * 1000.0).round() as i64);
    }
    let (date_part, time_part) = match s.split_once(' ').or_else(|| s.split_once('T')) {
        Some((d, t)) => (d, Some(t.trim_end_matches('Z'))),
        None => (s, None),
    };
    let mut dp = date_part.split('-');
    let (y, m, d): (i64, i64, i64) = (dp.next()?.parse().ok()?, dp.next()?.parse().ok()?, dp.next()?.parse().ok()?);
    let (hh, mm, ss, ms) = if let Some(tp) = time_part {
        let (hms, frac) = tp.split_once('.').unwrap_or((tp, ""));
        let mut t = hms.split(':');
        let hh: i64 = t.next()?.parse().ok()?;
        let mm: i64 = t.next()?.parse().ok()?;
        let ss: i64 = t.next()?.parse().ok()?;
        let ms: i64 = if frac.is_empty() { 0 } else {
            let padded = format!("{frac:0<3}");
            padded[..3].parse().ok()?
        };
        (hh, mm, ss, ms)
    } else {
        (0, 0, 0, 0)
    };
    Some(crate::transcript::unix_from_fields(y, m, d, hh, mm, ss) * 1000 + ms)
}

pub(crate) fn row_req_ms(r: &Row<'_>, idx: usize) -> Result<i64, StoreError> {
    sqlite_to_unix_ms(r.get_ref(idx)?).map_err(Into::into)
}

pub(crate) fn row_opt_ms(r: &Row<'_>, idx: usize) -> Result<Option<i64>, StoreError> {
    match r.get_ref(idx)? {
        ValueRef::Null => Ok(None),
        other => sqlite_to_unix_ms(other).map(Some).map_err(Into::into),
    }
}

pub(crate) fn configure_connection(conn: &Connection, wal: bool) -> Result<(), StoreError> {
    conn.busy_timeout(Duration::from_secs(5))?;
    if wal {
        let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    }
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(())
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CoreSessionStore {
    conn: Mutex<Connection>,
    recovered: bool,
}

impl CoreSessionStore {
    pub fn open_path(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        match Self::try_open_and_migrate(path) {
            Ok(conn) => Ok(Self { conn: Mutex::new(conn), recovered: false }),
            Err(err @ StoreError::Corruption { .. }) if path.exists() => {
                Self::move_corrupt_files_aside(path).map_err(|_| err)?;
                let conn = Self::try_open_and_migrate(path)?;
                Ok(Self { conn: Mutex::new(conn), recovered: true })
            }
            Err(err) => Err(err),
        }
    }

    pub fn open_memory() -> Result<Self, StoreError> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&conn, false)?;
        migrate_session_db(&mut conn)?;
        Ok(Self { conn: Mutex::new(conn), recovered: false })
    }

    fn try_open_and_migrate(path: &Path) -> Result<Connection, StoreError> {
        let mut conn = Connection::open(path)?;
        configure_connection(&conn, true)?;
        migrate_session_db(&mut conn)?;
        Ok(conn)
    }

    fn move_corrupt_files_aside(path: &Path) -> Result<(), StoreError> {
        let suffix = format!("corrupt-{}", uuid::Uuid::new_v4());
        let base = path.to_string_lossy();
        let mut moved_main = false;
        for ext in ["", "-wal", "-shm"] {
            let src = Path::new(&format!("{base}{ext}")).to_path_buf();
            let dst = Path::new(&format!("{base}.{suffix}{ext}")).to_path_buf();
            if src.exists() {
                match std::fs::rename(&src, &dst) {
                    Ok(()) => if ext.is_empty() { moved_main = true; }
                    Err(e) => if ext.is_empty() { return Err(e.into()); }
                }
            }
        }
        if !moved_main {
            return Err(StoreError::Io { message: "Could not move corrupt database".into() });
        }
        Ok(())
    }

    /// Expose raw connection for white-box tests in `store::tests`.
    #[cfg(test)]
    pub(crate) fn with_conn<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T, StoreError>) -> Result<T, StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut conn)
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CoreSessionStore {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn open(path: String) -> Result<Self, StoreError> {
        Self::open_path(Path::new(&path))
    }

    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::open_memory()
    }

    pub fn recovered_from_corruption(&self) -> bool { self.recovered }

    pub fn load_all(&self) -> Result<StoreLoadAllResult, StoreError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        load_all_rows(&conn)
    }

    pub fn load_scrollback(&self, session_id: String) -> Option<Vec<u8>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row("SELECT terminalScrollback FROM session WHERE id = ?1", [&session_id], |r| r.get(0))
            .optional().ok().flatten()
    }

    /// B13: updates scrollback unconditionally (trimmed buffers always persist).
    pub fn update_scrollback(&self, session_id: String, scrollback: Vec<u8>) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE session SET terminalScrollback = ?1 WHERE id = ?2", params![scrollback, session_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_project(&self, project: CoreProjectRecord) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        upsert_project(&mut conn, &project)
    }

    pub fn save_session(&self, session: CoreSessionRecord) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        upsert_sessions(&mut conn, &[session])
    }

    pub fn save_sessions(&self, sessions: Vec<CoreSessionRecord>) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        upsert_sessions(&mut conn, &sessions)
    }

    pub fn delete_session(&self, session_id: String) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM session WHERE id = ?1", [&session_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_project(&self, project_id: String) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM project WHERE id = ?1", [&project_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn load_kanban_boards(&self) -> Result<Vec<CoreKanbanBoardRecord>, StoreError> {
        load_kanban_boards(&self.conn.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn load_kanban_board(&self, id: String) -> Result<Option<CoreKanbanBoardRecord>, StoreError> {
        load_kanban_board(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), &id)
    }

    pub fn load_kanban_board_for_project(&self, project_id: Option<String>) -> Result<Option<CoreKanbanBoardRecord>, StoreError> {
        load_kanban_board_for_project(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), project_id.as_deref())
    }

    pub fn save_kanban_board(&self, board: CoreKanbanBoardRecord) -> Result<(), StoreError> {
        save_kanban_board(&mut self.conn.lock().unwrap_or_else(|e| e.into_inner()), &board)
    }

    pub fn delete_kanban_board(&self, id: String) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM kanban_column WHERE boardID = ?1", [&id])?;
        tx.execute("DELETE FROM kanban_board WHERE id = ?1", [&id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn load_review_comments(&self, session_id: String) -> Result<Vec<CoreReviewCommentRecord>, StoreError> {
        load_review_comments(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), &session_id)
    }

    pub fn save_review_comment(&self, comment: CoreReviewCommentRecord) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO review_comment (id, sessionID, filePath, anchorSide, anchorLine, body, createdAt, updatedAt, sentAt)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(id) DO UPDATE SET
                sessionID=excluded.sessionID, filePath=excluded.filePath, anchorSide=excluded.anchorSide,
                anchorLine=excluded.anchorLine, body=excluded.body, createdAt=excluded.createdAt,
                updatedAt=excluded.updatedAt, sentAt=excluded.sentAt",
            params![
                comment.id, comment.session_id, comment.file_path, comment.anchor_side, comment.anchor_line,
                comment.body, unix_ms_to_sqlite(comment.created_at_unix_ms),
                unix_ms_to_sqlite(comment.updated_at_unix_ms),
                comment.sent_at_unix_ms.map(unix_ms_to_sqlite),
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn mark_review_comments_sent(&self, session_id: String, comment_ids: Vec<String>, sent_at_unix_ms: i64) -> Result<(), StoreError> {
        if comment_ids.is_empty() { return Ok(()); }
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ts = unix_ms_to_sqlite(sent_at_unix_ms);
        for cid in comment_ids {
            let changed = tx.execute(
                "UPDATE review_comment SET sentAt = ?1, updatedAt = ?1 WHERE id = ?2 AND sessionID = ?3",
                params![ts, cid, session_id],
            )?;
            if changed == 0 {
                return Err(StoreError::CommentNotFound { id: cid });
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_review_comment(&self, id: String) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM review_comment WHERE id = ?1", [&id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_review_comments(&self, session_id: String) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM review_comment WHERE sessionID = ?1", [&session_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn load_reviewed_files(&self, session_id: String) -> Result<Vec<CoreReviewedFileRecord>, StoreError> {
        load_reviewed_files(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), &session_id)
    }

    pub fn save_reviewed_file(&self, file: CoreReviewedFileRecord) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR REPLACE INTO review_viewed_file (sessionID, scope, filePath, diffFingerprint, viewedAt)
             VALUES (?1,?2,?3,?4,?5)",
            params![file.session_id, file.scope, file.file_path, file.diff_fingerprint, unix_ms_to_sqlite(file.viewed_at_unix_ms)],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_reviewed_file(&self, session_id: String, scope: String, file_path: String) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM review_viewed_file WHERE sessionID = ?1 AND scope = ?2 AND filePath = ?3",
            params![session_id, scope, file_path],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn save_attribution_session(&self, snapshot: CoreAttributionSessionRecord) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO attribution_session (sessionID, projectID, repositoryKey, agent, model, title, prompt, combinedPatchID, createdAt)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(sessionID, repositoryKey) DO UPDATE SET
                projectID=excluded.projectID, agent=excluded.agent, model=excluded.model,
                title=excluded.title, prompt=excluded.prompt, combinedPatchID=excluded.combinedPatchID,
                createdAt=excluded.createdAt",
            params![
                snapshot.session_id, snapshot.project_id, snapshot.repository_key, snapshot.agent.case_name(),
                snapshot.model, snapshot.title, snapshot.prompt, snapshot.combined_patch_id,
                unix_ms_to_sqlite(snapshot.created_at_unix_ms),
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn load_attribution_sessions(&self, repository_key: String) -> Result<Vec<CoreAttributionSessionRecord>, StoreError> {
        load_attribution_sessions(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), &repository_key)
    }

    pub fn save_attributed_commits(
        &self,
        commits: Vec<CoreAttributedCommitRecord>,
        links: Vec<CoreAttributedCommitLinkRecord>,
    ) -> Result<(), StoreError> {
        if commits.is_empty() && links.is_empty() { return Ok(()); }
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for c in commits {
            tx.execute(
                "INSERT INTO attributed_commit (id, sessionID, repositoryKey, authorEmail, authorTime, patchID, originalSHA, agent, model, recordedAt)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                 ON CONFLICT(id) DO UPDATE SET
                    sessionID=excluded.sessionID, repositoryKey=excluded.repositoryKey, authorEmail=excluded.authorEmail,
                    authorTime=excluded.authorTime, patchID=excluded.patchID, originalSHA=excluded.originalSHA,
                    agent=excluded.agent, model=excluded.model, recordedAt=excluded.recordedAt",
                params![c.id, c.session_id, c.repository_key, c.author_email, c.author_time, c.patch_id, c.original_sha, c.agent.case_name(), c.model, unix_ms_to_sqlite(c.recorded_at_unix_ms)],
            )?;
        }
        for l in links {
            tx.execute(
                "INSERT OR IGNORE INTO attributed_commit_link (commitID, sha, source, verifiedAt) VALUES (?1,?2,?3,?4)",
                params![l.commit_id, l.sha, l.source, unix_ms_to_sqlite(l.verified_at_unix_ms)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_attributed_commits(&self, repository_key: String) -> Result<Vec<CoreAttributedCommitRecord>, StoreError> {
        load_attributed_commits(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), &repository_key)
    }

    pub fn load_attributed_commit_links(&self, repository_key: String) -> Result<Vec<CoreAttributedCommitLinkRecord>, StoreError> {
        load_attributed_commit_links(&self.conn.lock().unwrap_or_else(|e| e.into_inner()), &repository_key)
    }

    pub fn save_attributed_commit_links(&self, links: Vec<CoreAttributedCommitLinkRecord>) -> Result<(), StoreError> {
        if links.is_empty() { return Ok(()); }
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for l in links {
            tx.execute(
                "INSERT OR IGNORE INTO attributed_commit_link (commitID, sha, source, verifiedAt) VALUES (?1,?2,?3,?4)",
                params![l.commit_id, l.sha, l.source, unix_ms_to_sqlite(l.verified_at_unix_ms)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_all_commit_attribution(&self) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM attribution_session", [])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn decode_kanban_custom_columns_ffi(json: String) -> Vec<CoreKanbanColumnRecord> {
    decode_kanban_custom_columns(&json)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn migrate_session_database_up_to_ffi(path: String, stop_after: Option<String>) -> Result<(), StoreError> {
    let p = Path::new(&path);
    if let Some(parent) = p.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut conn = Connection::open(p)?;
    configure_connection(&conn, true)?;
    migrations::migrate_session_db_up_to(&mut conn, stop_after.as_deref())
}
