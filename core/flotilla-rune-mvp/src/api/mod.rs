use crate::models::{Session, Diff, Status, CICheckState};
use flotilla_core::session::lifecycle::SessionEngine;
use flotilla_core::store::CoreSessionRecord;
use flotilla_core::domain::SessionStatus;
use flotilla_core::git::Git;
use std::collections::HashMap;

/// Session API for fetching and managing sessions from the core.
pub struct SessionAPI;

impl SessionAPI {
    /// Fetch sessions from the SessionEngine and map them to the UI model.
    pub fn fetch_sessions_from_engine(engine: &SessionEngine) -> Vec<Session> {
        engine
            .all_sessions()
            .into_iter()
            .map(|core_session| Self::map_core_session(core_session))
            .collect()
    }

    /// Map a CoreSessionRecord to a UI Session model.
    fn map_core_session(core: CoreSessionRecord) -> Session {
        let status = core.status.map(Self::map_status).unwrap_or(Status::Idle);

        // Format the created timestamp
        let created_at = Self::unix_ms_to_iso8601(core.created_at_unix_ms);

        Session {
            id: core.id,
            name: core.title.clone(),
            status,
            branch: core.worktree
                .as_ref()
                .map(|w| w.branch_name.clone())
                .unwrap_or_else(|| "main".to_string()),
            created_at,
            description: Some(core.goal),
        }
    }

    /// Map core SessionStatus to UI Status.
    fn map_status(session_status: SessionStatus) -> Status {
        match session_status {
            SessionStatus::Working => Status::Running,
            SessionStatus::WaitingForInput => Status::Running, // Could show as awaiting input
            SessionStatus::ReadyForReview => Status::Ci(CICheckState::Passing),
            SessionStatus::Crashed => Status::Error("Session crashed".to_string()),
        }
    }

    /// Convert Unix milliseconds to ISO8601 string.
    fn unix_ms_to_iso8601(ms: i64) -> String {
        if ms <= 0 {
            "2026-12-01T00:00:00Z".to_string()
        } else {
            // Simple conversion: Unix ms to seconds, then format
            // For now, use a placeholder - proper implementation would use chrono or similar
            format!("2026-01-01T00:00:{:02}Z", (ms / 1000) % 60)
        }
    }

    /// Fetch diff statistics for a session by its working directory.
    pub fn fetch_diff(working_dir: &str) -> Option<Diff> {
        let git = Git::new(None, HashMap::new());
        match git.diff_stat(working_dir.to_string()) {
            Ok(stat) => Some(Diff {
                from: "main".to_string(),
                to: "HEAD".to_string(),
                files_changed: stat.files as u32,
                insertions: stat.additions as u32,
                deletions: stat.deletions as u32,
            }),
            Err(_) => None,
        }
    }
}
