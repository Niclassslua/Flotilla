//! Fleet presentation: session grouping and dock badge logic
//! Implements FleetAttention (oldest-first grouping by status)

pub mod draft;
pub mod fixture;
pub mod sidebar;
pub mod status;

use crate::domain::SessionStatus;
use std::collections::HashSet;
use uuid::Uuid;

pub type SessionId = Uuid;

#[derive(Debug, Clone)]
pub struct FleetAttention {
    pub waiting: Vec<SessionId>,
    pub ready_for_review: Vec<SessionId>,
    pub crashed: Vec<SessionId>,
    pub working: Vec<SessionId>,
    pub dock_badge_label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SessionSummary {
    pub id: SessionId,
    pub status: SessionStatus,
}

#[derive(Debug, Clone)]
pub struct FleetPresentation {
    pub attention: FleetAttention,
}

/// Compute FleetAttention grouping from sessions list
/// Rule: oldest-first by activity time (placeholder - would be statusChangedAt ?? lastActiveAt)
/// Groups: waiting > review > crashed > working (mutually exclusive)
/// Dock badge: waiting.count only (not review/crashed)
pub fn present_fleet(
    sessions: &[SessionSummary],
    _ci_failing: &HashSet<SessionId>,
) -> FleetAttention {
    let mut waiting = Vec::new();
    let mut ready_for_review = Vec::new();
    let mut crashed = Vec::new();
    let mut working = Vec::new();

    for session in sessions {
        // Priority: Waiting > Review > Crashed > Working
        match session.status {
            SessionStatus::WaitingForInput => waiting.push(session.id),
            SessionStatus::ReadyForReview => ready_for_review.push(session.id),
            SessionStatus::Crashed => crashed.push(session.id),
            SessionStatus::Working => working.push(session.id),
        }
    }

    let dock_badge_label = if waiting.is_empty() {
        None
    } else {
        Some(waiting.len().to_string())
    };

    FleetAttention {
        waiting,
        ready_for_review,
        crashed,
        working,
        dock_badge_label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fleet_empty() {
        let result = present_fleet(&[], &HashSet::new());
        assert!(result.waiting.is_empty());
        assert!(result.dock_badge_label.is_none());
    }

    #[test]
    fn test_dock_badge_waiting_count() {
        let sessions = vec![
            SessionSummary {
                id: Uuid::new_v4(),
                status: SessionStatus::WaitingForInput,
            },
            SessionSummary {
                id: Uuid::new_v4(),
                status: SessionStatus::WaitingForInput,
            },
            SessionSummary {
                id: Uuid::new_v4(),
                status: SessionStatus::ReadyForReview,
            },
        ];

        let result = present_fleet(&sessions, &HashSet::new());
        assert_eq!(result.waiting.len(), 2);
        assert_eq!(result.ready_for_review.len(), 1);
        assert_eq!(result.dock_badge_label, Some("2".to_string()));
    }
}
