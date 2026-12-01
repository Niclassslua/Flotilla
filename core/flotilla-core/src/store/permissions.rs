//! Standalone `permissions.sqlite` store with 30-day retention pruning.

use super::{
    configure_connection, migrate_permissions_db, sqlite_to_unix_ms, unix_ms_to_sqlite, StoreError,
};
use rusqlite::{params_from_iter, types::Value, Connection, TransactionBehavior};
use std::path::Path;
use std::sync::Mutex;

pub const PERMISSION_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CorePermissionPatternCount {
    pub pattern: String,
    pub tool: String,
    pub count: i64,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct CorePermissionLogStore {
    conn: Mutex<Connection>,
}

impl CorePermissionLogStore {
    pub fn open_path(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path)?;
        configure_connection(&conn, true)?;
        migrate_permissions_db(&mut conn)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn open_memory() -> Result<Self, StoreError> {
        let mut conn = Connection::open_in_memory()?;
        configure_connection(&conn, false)?;
        migrate_permissions_db(&mut conn)?;
        Ok(Self { conn: Mutex::new(conn) })
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
impl CorePermissionLogStore {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn open(path: String) -> Result<Self, StoreError> {
        Self::open_path(Path::new(&path))
    }

    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::open_memory()
    }

    pub fn record(
        &self,
        session_id: String,
        agent: String,
        tool: String,
        pattern: String,
        at_unix_ms: i64,
    ) -> Result<(), StoreError> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO permission_request (sessionID, agent, tool, pattern, createdAt) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![session_id, agent, tool, pattern, unix_ms_to_sqlite(at_unix_ms)],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn top_patterns(
        &self,
        since_unix_ms: i64,
        agent: Option<String>,
        session_ids: Option<Vec<String>>,
        limit: i64,
    ) -> Result<Vec<CorePermissionPatternCount>, StoreError> {
        if session_ids.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Vec::new());
        }
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut sql = String::from(
            "SELECT pattern, tool, COUNT(*) AS count FROM permission_request WHERE createdAt >= ?1",
        );
        let mut args: Vec<Value> = vec![Value::Text(unix_ms_to_sqlite(since_unix_ms))];
        if let Some(a) = agent {
            args.push(Value::Text(a));
            sql.push_str(&format!(" AND agent = ?{}", args.len()));
        }
        if let Some(ids) = session_ids {
            let start = args.len() + 1;
            let placeholders: Vec<String> = (0..ids.len()).map(|i| format!("?{}", start + i)).collect();
            for id in ids {
                args.push(Value::Text(id));
            }
            sql.push_str(&format!(" AND sessionID IN ({})", placeholders.join(",")));
        }
        args.push(Value::Integer(limit));
        sql.push_str(&format!(" GROUP BY pattern ORDER BY count DESC LIMIT ?{}", args.len()));

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), |r| {
            Ok(CorePermissionPatternCount {
                pattern: r.get(0)?,
                tool: r.get(1)?,
                count: r.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn prune_expired(&self, now_unix_ms: i64) -> Result<(), StoreError> {
        let cutoff = unix_ms_to_sqlite(now_unix_ms.saturating_sub(PERMISSION_RETENTION_MS));
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM permission_request WHERE createdAt < ?1", [cutoff])?;
        tx.commit()?;
        Ok(())
    }

    /// Reads an ISO/SQLite timestamp to unix milliseconds (helper for tests/migration parity).
    pub fn count_all(&self) -> Result<i64, StoreError> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.query_row("SELECT COUNT(*) FROM permission_request", [], |r| r.get(0)).map_err(Into::into)
    }
}

#[allow(dead_code)]
fn _keep_import(_: rusqlite::types::ValueRef<'_>) {
    let _ = sqlite_to_unix_ms;
}
