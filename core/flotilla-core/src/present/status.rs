//! Status presentation: map SessionStatus to badge display

use crate::domain::{SessionStatus, SessionWaitingReason};

#[derive(Debug, Clone)]
pub struct StatusPresentation {
    pub label: String,
    pub color: (u8, u8, u8), // RGB
    pub glyph: String,       // SF Symbol name
}

/// Map session status to badge display properties
/// Colors from design/tokens.json dark palette
pub fn present_status(status: SessionStatus) -> StatusPresentation {
    match status {
        SessionStatus::Working => StatusPresentation {
            label: "Working".to_string(),
            color: (30, 201, 142), // teal #1ec98e
            glyph: "play.circle.fill".to_string(),
        },
        SessionStatus::WaitingForInput => StatusPresentation {
            label: "Needs input".to_string(),
            color: (255, 153, 0), // orange #ff9900
            glyph: "clock.badge".to_string(),
        },
        SessionStatus::ReadyForReview => StatusPresentation {
            label: "Ready for review".to_string(),
            color: (0, 217, 255), // cyan #00d9ff
            glyph: "checkmark.circle".to_string(),
        },
        SessionStatus::Crashed => StatusPresentation {
            label: "Crashed".to_string(),
            color: (255, 85, 85), // red #ff5555
            glyph: "xmark.circle.fill".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_working_status() {
        let result = present_status(SessionStatus::Working);
        assert_eq!(result.label, "Working");
        assert_eq!(result.color, (30, 201, 142));
    }

    #[test]
    fn test_waiting_status() {
        let result = present_status(SessionStatus::WaitingForInput);
        assert!(result.label.contains("input"));
        assert_eq!(result.color, (255, 153, 0));
    }

    #[test]
    fn test_crashed_status() {
        let result = present_status(SessionStatus::Crashed);
        assert_eq!(result.label, "Crashed");
        assert_eq!(result.color, (255, 85, 85));
    }
}

