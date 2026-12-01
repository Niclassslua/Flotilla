/// Fleet presentation: grouping sessions by attention, oldest-first within each group.
///
/// This module encodes the exact rules from FleetAttention.swift and the sidebar search
/// from AppStore.sidebarFilter(), making fleet composition and prioritization available
/// to both Mac (via Swift bridge) and Linux (direct Rust).

use uuid::Uuid;
use std::collections::{HashMap, HashSet};

pub use crate::present::status::{SessionStatus, WaitingReason};

/// A session identifier — matches SessionKit's UUID.
pub type SessionId = Uuid;
pub type ProjectId = Uuid;

/// Minimal session data for fleet presentation.
/// Real Session types from SessionKit are richer; this is the slice we need.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRef {
    pub id: SessionId,
    pub project_id: Option<ProjectId>,
    pub title: String,
    pub goal: String,
    pub status: SessionStatus,
    /// Most recent state change timestamp. If None, use `last_active_at`.
    pub status_changed_at: Option<std::time::SystemTime>,
    /// Last time the session produced output or was interacted with.
    pub last_active_at: std::time::SystemTime,
    /// Git branch name if this session has a worktree.
    pub branch_name: Option<String>,
}

impl SessionRef {
    /// Sort key: oldest first (earliest change or activity date).
    fn sort_key(&self) -> std::time::SystemTime {
        self.status_changed_at.unwrap_or(self.last_active_at)
    }
}

/// Minimal project data for sidebar filtering and grouping.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectRef {
    pub id: ProjectId,
    pub name: String,
}

/// Sessions grouped by urgency, plus metadata for Dock badge and presentation.
/// Rules from FleetAttention.swift (lines 19–33) + dock badge rule (38–40).
#[derive(Debug, Clone, PartialEq)]
pub struct FleetPresentation {
    /// Blocked on user action — sessions in `.waitingForInput` or CI-failing.
    /// Oldest first within this group. Only these count for Dock badge.
    pub waiting: Vec<SessionId>,
    /// Ready for review — ordered oldest first.
    pub ready_for_review: Vec<SessionId>,
    /// Crashed — ordered oldest first.
    pub crashed: Vec<SessionId>,
    /// Working — ordered oldest first.
    pub working: Vec<SessionId>,
    /// Dock badge label: `waiting.len()` as string, or None if empty.
    pub dock_badge_label: Option<String>,
}

impl FleetPresentation {
    /// Sort all sessions oldest-first by their sort key, then partition into
    /// four mutually-exclusive groups by status and CI-failing set.
    /// A session appears in only one group, with priority: Waiting > Review > Crashed > Working.
    pub fn from_sessions(sessions: &[SessionRef], ci_failing: &HashSet<SessionId>) -> Self {
        // Sort sessions oldest-first.
        let mut ordered = sessions.to_vec();
        ordered.sort_by_key(|s| s.sort_key());

        // Compute "needs you" set: waiting status OR in CI-failing.
        let needs_you: Vec<SessionId> = ordered
            .iter()
            .filter(|s| matches!(s.status, SessionStatus::WaitingForInput(_)) || ci_failing.contains(&s.id))
            .map(|s| s.id)
            .collect();
        let needs_you_ids: HashSet<SessionId> = needs_you.iter().copied().collect();

        // Partition into groups, maintaining oldest-first order and respecting exclusivity.
        let waiting = needs_you;
        let ready_for_review: Vec<SessionId> = ordered
            .iter()
            .filter(|s| {
                matches!(s.status, SessionStatus::ReadyForReview) && !needs_you_ids.contains(&s.id)
            })
            .map(|s| s.id)
            .collect();
        let crashed: Vec<SessionId> = ordered
            .iter()
            .filter(|s| {
                matches!(s.status, SessionStatus::Crashed) && !needs_you_ids.contains(&s.id)
            })
            .map(|s| s.id)
            .collect();
        let working: Vec<SessionId> = ordered
            .iter()
            .filter(|s| {
                matches!(s.status, SessionStatus::Working) && !needs_you_ids.contains(&s.id)
            })
            .map(|s| s.id)
            .collect();

        // Dock badge: only waiting count.
        let dock_badge_label = if waiting.is_empty() {
            None
        } else {
            Some(waiting.len().to_string())
        };

        Self {
            waiting,
            ready_for_review,
            crashed,
            working,
            dock_badge_label,
        }
    }
}

/// Fleet grouped by project, with search filtering and collapse state.
/// Rules from FleetSidebar.swift (lines 405–442).
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectGroup {
    pub project: ProjectRef,
    pub sessions: Vec<SessionId>,
    pub is_collapsed: bool,
}

/// Result of a fleet search + grouping operation.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    /// Projects that have matching sessions, in display order (by recency).
    pub projects: Vec<ProjectGroup>,
    /// General (unassigned) sessions that matched the query.
    pub general_sessions: Vec<SessionId>,
}

/// Search for sessions matching a query string across title, goal, and branch.
/// Empty query returns all sessions grouped by project, respecting collapse state.
/// Non-empty query returns only matching projects/sessions, with collapse state ignored.
pub fn search_fleet(
    projects: &[ProjectRef],
    sessions: &[SessionRef],
    query: &str,
    collapsed_project_ids: &HashSet<ProjectId>,
) -> SearchResult {
    let query = query.trim();

    if query.is_empty() {
        // No search: return all sessions grouped by project, respecting collapse state.
        let mut sessions_by_project: HashMap<ProjectId, Vec<SessionId>> = HashMap::new();
        let mut general_sessions = Vec::new();

        for session in sessions {
            if let Some(project_id) = session.project_id {
                sessions_by_project
                    .entry(project_id)
                    .or_insert_with(Vec::new)
                    .push(session.id);
            } else {
                general_sessions.push(session.id);
            }
        }

        // Sort sessions within each project by most-recent activity (oldest-first by sort_key).
        for sessions_in_project in sessions_by_project.values_mut() {
            let mut sorted: Vec<SessionRef> = sessions
                .iter()
                .filter(|s| sessions_in_project.contains(&s.id))
                .cloned()
                .collect();
            sorted.sort_by_key(|s| s.sort_key());
            *sessions_in_project = sorted.iter().map(|s| s.id).collect();
        }

        // Build project list in input order.
        let project_groups: Vec<ProjectGroup> = projects
            .iter()
            .filter_map(|p| {
                sessions_by_project.get(&p.id).map(|sess_ids| ProjectGroup {
                    project: p.clone(),
                    sessions: sess_ids.clone(),
                    is_collapsed: collapsed_project_ids.contains(&p.id),
                })
            })
            .collect();

        SearchResult {
            projects: project_groups,
            general_sessions,
        }
    } else {
        // Search: case-insensitive match on project name, session title, goal, or branch.
        let query_lower = query.to_lowercase();

        // Find projects matching by name.
        let matching_projects: HashSet<ProjectId> = projects
            .iter()
            .filter(|p| p.name.to_lowercase().contains(&query_lower))
            .map(|p| p.id)
            .collect();

        // Find sessions matching by title, goal, or branch.
        let matching_sessions: Vec<SessionRef> = sessions
            .iter()
            .filter(|s| {
                s.title.to_lowercase().contains(&query_lower)
                    || s.goal.to_lowercase().contains(&query_lower)
                    || s.branch_name
                        .as_ref()
                        .map(|b| b.to_lowercase().contains(&query_lower))
                        .unwrap_or(false)
            })
            .cloned()
            .collect();

        // Build sessionsByProject: include matching sessions + all sessions under matching projects.
        let mut sessions_by_project: HashMap<ProjectId, Vec<SessionRef>> = HashMap::new();
        for session in &matching_sessions {
            if let Some(project_id) = session.project_id {
                sessions_by_project
                    .entry(project_id)
                    .or_insert_with(Vec::new)
                    .push(session.clone());
            }
        }
        // Add all sessions under matching projects (even if they don't match the query).
        for session in sessions {
            if let Some(project_id) = session.project_id {
                if matching_projects.contains(&project_id) && !sessions_by_project.contains_key(&project_id) {
                    sessions_by_project.insert(project_id, Vec::new());
                }
            }
        }
        // Backfill all sessions for matching projects.
        for session in sessions {
            if let Some(project_id) = session.project_id {
                if matching_projects.contains(&project_id) {
                    if !sessions_by_project[&project_id].iter().any(|s| s.id == session.id) {
                        sessions_by_project
                            .get_mut(&project_id)
                            .unwrap()
                            .push(session.clone());
                    }
                }
            }
        }

        // Build project list: only projects with matching sessions.
        let mut result_projects: Vec<ProjectGroup> = projects
            .iter()
            .filter_map(|p| {
                sessions_by_project.get(&p.id).map(|sess_refs| {
                    let mut sorted_sessions = sess_refs.clone();
                    sorted_sessions.sort_by_key(|s| s.sort_key());
                    ProjectGroup {
                        project: p.clone(),
                        sessions: sorted_sessions.iter().map(|s| s.id).collect(),
                        is_collapsed: false, // Search results are always expanded.
                    }
                })
            })
            .collect();

        // Sort projects by most-recent session activity (oldest-first).
        result_projects.sort_by_key(|pg| {
            pg.sessions
                .iter()
                .filter_map(|sess_id| matching_sessions.iter().find(|s| s.id == *sess_id))
                .min_by_key(|s| s.sort_key())
                .map(|s| s.sort_key())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        });

        // General sessions that matched the query.
        let general_sessions: Vec<SessionId> = matching_sessions
            .iter()
            .filter(|s| s.project_id.is_none())
            .map(|s| s.id)
            .collect();

        SearchResult {
            projects: result_projects,
            general_sessions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_session(id: Uuid, title: &str, status: SessionStatus, now: std::time::SystemTime) -> SessionRef {
        SessionRef {
            id,
            project_id: None,
            title: title.to_string(),
            goal: String::new(),
            status,
            status_changed_at: Some(now),
            last_active_at: now,
            branch_name: None,
        }
    }

    #[test]
    fn test_fleet_attention_empty() {
        let result = FleetPresentation::from_sessions(&[], &HashSet::new());
        assert!(result.waiting.is_empty());
        assert!(result.ready_for_review.is_empty());
        assert!(result.crashed.is_empty());
        assert!(result.working.is_empty());
        assert!(result.dock_badge_label.is_none());
    }

    #[test]
    fn test_fleet_attention_all_statuses() {
        let now = std::time::SystemTime::now();
        let sessions = vec![
            make_session(Uuid::nil(), "working", SessionStatus::Working, now),
            make_session(
                Uuid::from_bytes([1; 16]),
                "waiting",
                SessionStatus::WaitingForInput(WaitingReason::Permission),
                now,
            ),
            make_session(Uuid::from_bytes([2; 16]), "review", SessionStatus::ReadyForReview, now),
            make_session(Uuid::from_bytes([3; 16]), "crashed", SessionStatus::Crashed, now),
        ];

        let result = FleetPresentation::from_sessions(&sessions, &HashSet::new());
        assert_eq!(result.waiting.len(), 1);
        assert_eq!(result.ready_for_review.len(), 1);
        assert_eq!(result.crashed.len(), 1);
        assert_eq!(result.working.len(), 1);
        assert_eq!(result.dock_badge_label, Some("1".to_string()));
    }

    #[test]
    fn test_fleet_attention_oldest_first() {
        let now = std::time::SystemTime::now();
        let old = now - std::time::Duration::from_secs(100);
        let recent = now - std::time::Duration::from_secs(10);

        let sessions = vec![
            make_session(
                Uuid::from_bytes([1; 16]),
                "recent_working",
                SessionStatus::Working,
                recent,
            ),
            make_session(Uuid::nil(), "old_working", SessionStatus::Working, old),
        ];

        let result = FleetPresentation::from_sessions(&sessions, &HashSet::new());
        assert_eq!(result.working.len(), 2);
        // Oldest first.
        assert_eq!(result.working[0], Uuid::nil());
        assert_eq!(result.working[1], Uuid::from_bytes([1; 16]));
    }

    #[test]
    fn test_fleet_attention_mutually_exclusive_groups() {
        let now = std::time::SystemTime::now();
        let waiting_id = Uuid::from_bytes([1; 16]);
        let sessions = vec![make_session(
            waiting_id,
            "waiting_and_ready",
            SessionStatus::WaitingForInput(WaitingReason::Question),
            now,
        )];

        let result = FleetPresentation::from_sessions(&sessions, &HashSet::new());
        // Session should appear in waiting, not ready_for_review.
        assert_eq!(result.waiting.len(), 1);
        assert_eq!(result.ready_for_review.len(), 0);
        assert_eq!(result.crashed.len(), 0);
        assert_eq!(result.working.len(), 0);
    }

    #[test]
    fn test_fleet_attention_ci_failing_moves_to_waiting() {
        let now = std::time::SystemTime::now();
        let session_id = Uuid::from_bytes([1; 16]);
        let sessions = vec![make_session(session_id, "ready_but_ci_failing", SessionStatus::ReadyForReview, now)];

        let mut ci_failing = HashSet::new();
        ci_failing.insert(session_id);

        let result = FleetPresentation::from_sessions(&sessions, &ci_failing);
        // Session should move to waiting because CI is failing.
        assert_eq!(result.waiting.len(), 1);
        assert_eq!(result.ready_for_review.len(), 0);
        assert_eq!(result.dock_badge_label, Some("1".to_string()));
    }

    #[test]
    fn test_dock_badge_only_counts_waiting() {
        let now = std::time::SystemTime::now();
        let sessions = vec![
            make_session(
                Uuid::nil(),
                "waiting",
                SessionStatus::WaitingForInput(WaitingReason::Permission),
                now,
            ),
            make_session(Uuid::from_bytes([1; 16]), "ready", SessionStatus::ReadyForReview, now),
            make_session(Uuid::from_bytes([2; 16]), "crashed", SessionStatus::Crashed, now),
        ];

        let result = FleetPresentation::from_sessions(&sessions, &HashSet::new());
        // Dock badge = waiting count only.
        assert_eq!(result.dock_badge_label, Some("1".to_string()));
    }

    #[test]
    fn test_dock_badge_empty_no_badge() {
        let now = std::time::SystemTime::now();
        let sessions = vec![
            make_session(Uuid::nil(), "working", SessionStatus::Working, now),
            make_session(Uuid::from_bytes([1; 16]), "ready", SessionStatus::ReadyForReview, now),
        ];

        let result = FleetPresentation::from_sessions(&sessions, &HashSet::new());
        assert!(result.dock_badge_label.is_none());
    }

    #[test]
    fn test_search_empty_query_returns_all_sessions() {
        let project_a = ProjectRef {
            id: Uuid::nil(),
            name: "Project A".to_string(),
        };
        let session_a = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Session A".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };
        let general_session = SessionRef {
            id: Uuid::from_bytes([2; 16]),
            project_id: None,
            title: "General Session".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let result = search_fleet(&[project_a], &[session_a, general_session], "", &HashSet::new());
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].sessions.len(), 1);
        assert_eq!(result.general_sessions.len(), 1);
    }

    #[test]
    fn test_search_matches_title() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session_match = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Fix Bug".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };
        let session_no_match = SessionRef {
            id: Uuid::from_bytes([2; 16]),
            project_id: Some(Uuid::nil()),
            title: "Other Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let result = search_fleet(&[project], &[session_match, session_no_match], "bug", &HashSet::new());
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].sessions.len(), 1);
        assert_eq!(result.projects[0].sessions[0], Uuid::from_bytes([1; 16]));
    }

    #[test]
    fn test_search_matches_goal() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Task".to_string(),
            goal: "Optimize performance".to_string(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let result = search_fleet(&[project], &[session], "optimize", &HashSet::new());
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].sessions.len(), 1);
    }

    #[test]
    fn test_search_matches_branch() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: Some("feature/cleanup".to_string()),
        };

        let result = search_fleet(&[project], &[session], "cleanup", &HashSet::new());
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].sessions.len(), 1);
    }

    #[test]
    fn test_search_case_insensitive() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "FIX BUG".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let result = search_fleet(&[project], &[session], "fix", &HashSet::new());
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].sessions.len(), 1);
    }

    #[test]
    fn test_search_matches_project_name() {
        let project_a = ProjectRef {
            id: Uuid::nil(),
            name: "WebApp".to_string(),
        };
        let project_b = ProjectRef {
            id: Uuid::from_bytes([1; 16]),
            name: "Mobile".to_string(),
        };
        let session_a = SessionRef {
            id: Uuid::from_bytes([2; 16]),
            project_id: Some(Uuid::nil()),
            title: "Generic Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };
        let session_b = SessionRef {
            id: Uuid::from_bytes([3; 16]),
            project_id: Some(Uuid::from_bytes([1; 16])),
            title: "Generic Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let result = search_fleet(
            &[project_a, project_b],
            &[session_a, session_b],
            "webapp",
            &HashSet::new(),
        );
        // Project A matches, so include its sessions even if not title-matched.
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].project.name, "WebApp");
        assert_eq!(result.projects[0].sessions.len(), 1);
    }

    #[test]
    fn test_search_respects_collapse_state_when_no_query() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let mut collapsed = HashSet::new();
        collapsed.insert(Uuid::nil());

        let result = search_fleet(&[project], &[session], "", &collapsed);
        assert_eq!(result.projects.len(), 1);
        assert!(result.projects[0].is_collapsed);
    }

    #[test]
    fn test_search_ignores_collapse_state_when_query() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let mut collapsed = HashSet::new();
        collapsed.insert(Uuid::nil());

        let result = search_fleet(&[project], &[session], "task", &collapsed);
        assert_eq!(result.projects.len(), 1);
        assert!(!result.projects[0].is_collapsed); // Always expanded during search.
    }

    #[test]
    fn test_no_matches_returns_empty() {
        let project = ProjectRef {
            id: Uuid::nil(),
            name: "Project".to_string(),
        };
        let session = SessionRef {
            id: Uuid::from_bytes([1; 16]),
            project_id: Some(Uuid::nil()),
            title: "Task".to_string(),
            goal: String::new(),
            status: SessionStatus::Working,
            status_changed_at: None,
            last_active_at: std::time::SystemTime::now(),
            branch_name: None,
        };

        let result = search_fleet(&[project], &[session], "nomatch", &HashSet::new());
        assert!(result.projects.is_empty());
        assert!(result.general_sessions.is_empty());
    }
}
