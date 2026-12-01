/// Diff badge: Two-column display showing additions (green) and deletions (red).
///
/// MVP: placeholder structure only.
/// Full rendering deferred pending GPUI API stabilization.

use serde::{Deserialize, Serialize};

/// Diff statistics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffStats {
    pub additions: usize,
    pub deletions: usize,
}

/// Diff badge state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffState {
    Loading,
    Ready(DiffStats),
    Error(String),
    Stale,
}

/// Diff badge: displays addition/deletion line counts.
pub struct DiffBadge {
    state: DiffState,
}

impl DiffBadge {
    pub fn new(state: DiffState) -> Self {
        Self { state }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diff_state_creation() {
        let loading = DiffBadge::new(DiffState::Loading);
        assert_eq!(loading.state, DiffState::Loading);

        let stats = DiffStats {
            additions: 42,
            deletions: 7,
        };
        let ready = DiffBadge::new(DiffState::Ready(stats.clone()));
        match &ready.state {
            DiffState::Ready(s) => {
                assert_eq!(s.additions, 42);
                assert_eq!(s.deletions, 7);
            }
            _ => panic!("expected Ready state"),
        }
    }

    #[test]
    fn test_diff_stats_values() {
        let stats = DiffStats {
            additions: 100,
            deletions: 25,
        };
        assert_eq!(stats.additions, 100);
        assert_eq!(stats.deletions, 25);
    }
}

