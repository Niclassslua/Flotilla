//! Domain types and rules shared by every UI. Mirrors `SessionKit`.

/// Mirrors `SessionKit.SessionStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SessionStatus {
    Working,
    WaitingForInput,
    ReadyForReview,
    Crashed,
}

/// The only place transition legality is decided — the Rust twin of
/// `SessionStatusMachine.canTransition(from:to:)`.
///
/// A session with no status yet accepts any first status. `Crashed` reopens
/// only through `Working` (an explicit restart). Self-transitions are refused.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn can_transition(from: Option<SessionStatus>, to: SessionStatus) -> bool {
    match from {
        None => true,
        Some(from) if from == to => false,
        Some(SessionStatus::Crashed) => to == SessionStatus::Working,
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionStatus::*;

    #[test]
    fn transitions() {
        assert!(can_transition(None, Crashed));
        assert!(!can_transition(Some(Working), Working));
        assert!(can_transition(Some(Working), ReadyForReview));
        assert!(can_transition(Some(Crashed), Working));
        assert!(!can_transition(Some(Crashed), WaitingForInput));
    }
}
