//! Shared copy and semantic tokens for session status indicators.

use crate::domain::{SessionStatus, SessionWaitingReason};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusColor {
    Working,
    Waiting,
    Review,
    Crashed,
    Unstarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusPresentation {
    pub label: &'static str,
    pub color: StatusColor,
    pub glyph: &'static str,
}

pub fn present_status(
    status: Option<SessionStatus>,
    reason: Option<SessionWaitingReason>,
) -> StatusPresentation {
    use SessionStatus::*;
    use SessionWaitingReason::*;
    let (label, color, glyph) = match status {
        Some(Working) => ("Working", StatusColor::Working, "gearshape.2"),
        Some(WaitingForInput) => {
            let (label, glyph) = match reason {
                Some(Permission) => ("Needs Permission", "lock.open"),
                Some(Question) => ("Needs Answer", "questionmark.bubble"),
                Some(PlanApproval) => ("Plan Ready", "list.clipboard"),
                Some(Ci) => ("CI Failing", "xmark.octagon"),
                None => ("Waiting for Input", "exclamationmark.circle"),
            };
            (label, StatusColor::Waiting, glyph)
        }
        Some(ReadyForReview) => ("Ready for Review", StatusColor::Review, "checkmark.circle"),
        Some(Crashed) => ("Crashed", StatusColor::Crashed, "xmark.octagon"),
        None => ("Unstarted", StatusColor::Unstarted, "circle.dotted"),
    };
    StatusPresentation {
        label,
        color,
        glyph,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_permission_from_generic_input() {
        let status = Some(SessionStatus::WaitingForInput);
        let permission = present_status(status, Some(SessionWaitingReason::Permission));
        assert_eq!(permission.label, "Needs Permission");
        assert_ne!(permission.glyph, present_status(status, None).glyph);
        assert_eq!(permission.color, StatusColor::Waiting);
    }
}
