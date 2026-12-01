/// Session status presentation: mappings from domain status to color, label, and glyph.
///
/// This module encodes the exact rules from StatusPresentation.swift (DesignSystem package),
/// making status semantics available to both Mac (via Swift bridge) and Linux (direct Rust).
/// Every status value maps to a fixed presentation: color (0-1 RGB), label string, SF Symbol name,
/// and whether the session is in a waiting state.

/// The session's current state from the agent's perspective.
/// A `None` status means the session has produced no signal yet ("Unstarted").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionStatus {
    Working,
    WaitingForInput(WaitingReason),
    ReadyForReview,
    Crashed,
}

/// The specific reason a session is blocked on user action.
/// Kept separate from `SessionStatus` so status-based boards can group every blocked
/// session under `waitingForInput` while the UI says what is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaitingReason {
    Permission,
    Question,
    PlanApproval,
    CI,
}

/// Presentation properties derived from a session status.
/// Used by both the terminal UI (Linux) and the Mac app (via Swift bridge).
#[derive(Debug, Clone, PartialEq)]
pub struct StatusPresentation {
    /// Label for user-facing UI: "Working", "Needs Permission", etc.
    pub label: &'static str,
    /// Compact label for dense surfaces (sidebar legend): "working", "waiting", etc.
    pub compact_label: Option<&'static str>,
    /// SF Symbol name (for Mac) or will map to Lucide name (for Linux).
    pub glyph: &'static str,
    /// True if the session is waiting (blocked on user action or CI).
    pub is_waiting: bool,
    /// RGB color in 0-1 range (dark mode). Caller applies appearance switching.
    pub color_dark: (f32, f32, f32),
    /// RGB color in 0-1 range (light mode).
    pub color_light: (f32, f32, f32),
}

impl StatusPresentation {
    /// Map a session status and optional waiting reason to its presentation.
    /// `status = None` represents "Unstarted".
    pub fn for_status(status: Option<SessionStatus>) -> Self {
        match status {
            Some(SessionStatus::Working) => Self {
                label: "Working",
                compact_label: Some("working"),
                glyph: "gearshape.2",
                is_waiting: false,
                color_dark: (0.19, 0.78, 0.64),   // teal
                color_light: (0.14, 0.62, 0.50),  // teal (darker for contrast)
            },
            Some(SessionStatus::WaitingForInput(reason)) => {
                match reason {
                    WaitingReason::Permission => Self {
                        label: "Needs Permission",
                        compact_label: None,
                        glyph: "lock.open",
                        is_waiting: true,
                        color_dark: (1.0, 0.58, 0.0),   // orange
                        color_light: (0.85, 0.45, 0.0),
                    },
                    WaitingReason::Question => Self {
                        label: "Needs Answer",
                        compact_label: None,
                        glyph: "questionmark.bubble",
                        is_waiting: true,
                        color_dark: (1.0, 0.58, 0.0),   // orange
                        color_light: (0.85, 0.45, 0.0),
                    },
                    WaitingReason::PlanApproval => Self {
                        label: "Plan Ready",
                        compact_label: None,
                        glyph: "list.clipboard",
                        is_waiting: true,
                        color_dark: (1.0, 0.58, 0.0),   // orange
                        color_light: (0.85, 0.45, 0.0),
                    },
                    WaitingReason::CI => Self {
                        label: "CI Failing",
                        compact_label: None,
                        glyph: "xmark.octagon",
                        is_waiting: true,
                        color_dark: (1.0, 0.58, 0.0),   // orange
                        color_light: (0.85, 0.45, 0.0),
                    },
                }
            }
            Some(SessionStatus::ReadyForReview) => Self {
                label: "Ready for Review",
                compact_label: Some("review"),
                glyph: "checkmark.circle",
                is_waiting: false,
                color_dark: (0.26, 0.72, 0.92),   // cyan
                color_light: (0.0, 0.5, 0.8),     // cyan (darker)
            },
            Some(SessionStatus::Crashed) => Self {
                label: "Crashed",
                compact_label: Some("crashed"),
                glyph: "xmark.octagon",
                is_waiting: false,
                color_dark: (1.0, 0.27, 0.23),    // red
                color_light: (0.85, 0.18, 0.14),  // red (darker)
            },
            None => Self {
                label: "Unstarted",
                compact_label: None,
                glyph: "circle.dotted",
                is_waiting: false,
                color_dark: (0.44, 0.44, 0.44),   // gray (white @ 0.44 opacity)
                color_light: (0.4, 0.4, 0.4),     // gray (black @ 0.4 opacity)
            },
        }
    }

    /// Statuses ordered by attention priority. Drives sidebar composition bar
    /// and legend so the most urgent state is always read first.
    pub fn attention_order() -> &'static [SessionStatus] {
        &[
            SessionStatus::WaitingForInput(WaitingReason::Permission),
            SessionStatus::Working,
            SessionStatus::ReadyForReview,
            SessionStatus::Crashed,
        ]
    }
}

/// Hex color string in #RRGGBB format from 0-1 RGB triple.
pub fn rgb_to_hex(r: f32, g: f32, b: f32) -> String {
    let r = (r * 255.0).round() as u8;
    let g = (g * 255.0).round() as u8;
    let b = (b * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_statuses_present() {
        let working = StatusPresentation::for_status(Some(SessionStatus::Working));
        assert_eq!(working.label, "Working");
        assert_eq!(working.is_waiting, false);
        assert!(working.compact_label.is_some());

        let waiting_perm = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Permission,
        )));
        assert_eq!(waiting_perm.label, "Needs Permission");
        assert_eq!(waiting_perm.is_waiting, true);

        let waiting_question = StatusPresentation::for_status(Some(
            SessionStatus::WaitingForInput(WaitingReason::Question),
        ));
        assert_eq!(waiting_question.label, "Needs Answer");
        assert_eq!(waiting_question.is_waiting, true);

        let waiting_plan = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::PlanApproval,
        )));
        assert_eq!(waiting_plan.label, "Plan Ready");
        assert_eq!(waiting_plan.is_waiting, true);

        let waiting_ci = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::CI,
        )));
        assert_eq!(waiting_ci.label, "CI Failing");
        assert_eq!(waiting_ci.is_waiting, true);

        let ready = StatusPresentation::for_status(Some(SessionStatus::ReadyForReview));
        assert_eq!(ready.label, "Ready for Review");
        assert_eq!(ready.is_waiting, false);
        assert!(ready.compact_label.is_some());

        let crashed = StatusPresentation::for_status(Some(SessionStatus::Crashed));
        assert_eq!(crashed.label, "Crashed");
        assert_eq!(crashed.is_waiting, false);
        assert!(crashed.compact_label.is_some());

        let unstarted = StatusPresentation::for_status(None);
        assert_eq!(unstarted.label, "Unstarted");
        assert_eq!(unstarted.is_waiting, false);
    }

    #[test]
    fn test_color_accuracy_dark_mode() {
        let working = StatusPresentation::for_status(Some(SessionStatus::Working));
        assert_eq!(working.color_dark, (0.19, 0.78, 0.64)); // teal

        let waiting = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Permission,
        )));
        assert_eq!(waiting.color_dark, (1.0, 0.58, 0.0)); // orange

        let ready = StatusPresentation::for_status(Some(SessionStatus::ReadyForReview));
        assert_eq!(ready.color_dark, (0.26, 0.72, 0.92)); // cyan

        let crashed = StatusPresentation::for_status(Some(SessionStatus::Crashed));
        assert_eq!(crashed.color_dark, (1.0, 0.27, 0.23)); // red
    }

    #[test]
    fn test_color_accuracy_light_mode() {
        let working = StatusPresentation::for_status(Some(SessionStatus::Working));
        assert_eq!(working.color_light, (0.14, 0.62, 0.50));

        let waiting = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Question,
        )));
        assert_eq!(waiting.color_light, (0.85, 0.45, 0.0));

        let ready = StatusPresentation::for_status(Some(SessionStatus::ReadyForReview));
        assert_eq!(ready.color_light, (0.0, 0.5, 0.8));

        let crashed = StatusPresentation::for_status(Some(SessionStatus::Crashed));
        assert_eq!(crashed.color_light, (0.85, 0.18, 0.14));
    }

    #[test]
    fn test_glyphs_distinct() {
        let working = StatusPresentation::for_status(Some(SessionStatus::Working));
        assert_eq!(working.glyph, "gearshape.2");

        let waiting_perm = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Permission,
        )));
        assert_eq!(waiting_perm.glyph, "lock.open");

        let waiting_question = StatusPresentation::for_status(Some(
            SessionStatus::WaitingForInput(WaitingReason::Question),
        ));
        assert_eq!(waiting_question.glyph, "questionmark.bubble");

        let waiting_plan = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::PlanApproval,
        )));
        assert_eq!(waiting_plan.glyph, "list.clipboard");

        let ready = StatusPresentation::for_status(Some(SessionStatus::ReadyForReview));
        assert_eq!(ready.glyph, "checkmark.circle");

        let crashed = StatusPresentation::for_status(Some(SessionStatus::Crashed));
        assert_eq!(crashed.glyph, "xmark.octagon");

        let unstarted = StatusPresentation::for_status(None);
        assert_eq!(unstarted.glyph, "circle.dotted");
    }

    #[test]
    fn test_compact_labels() {
        let working = StatusPresentation::for_status(Some(SessionStatus::Working));
        assert_eq!(working.compact_label, Some("working"));

        let waiting_perm = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Permission,
        )));
        assert!(waiting_perm.compact_label.is_none()); // sub-reasons have no compact label

        let ready = StatusPresentation::for_status(Some(SessionStatus::ReadyForReview));
        assert_eq!(ready.compact_label, Some("review"));

        let crashed = StatusPresentation::for_status(Some(SessionStatus::Crashed));
        assert_eq!(crashed.compact_label, Some("crashed"));

        let unstarted = StatusPresentation::for_status(None);
        assert!(unstarted.compact_label.is_none());
    }

    #[test]
    fn test_waiting_state_flag() {
        // All waiting reasons set is_waiting = true
        let perms = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Permission,
        )));
        assert!(perms.is_waiting);

        let question = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::Question,
        )));
        assert!(question.is_waiting);

        let plan = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::PlanApproval,
        )));
        assert!(plan.is_waiting);

        let ci = StatusPresentation::for_status(Some(SessionStatus::WaitingForInput(
            WaitingReason::CI,
        )));
        assert!(ci.is_waiting);

        // Non-waiting statuses
        let working = StatusPresentation::for_status(Some(SessionStatus::Working));
        assert!(!working.is_waiting);

        let ready = StatusPresentation::for_status(Some(SessionStatus::ReadyForReview));
        assert!(!ready.is_waiting);

        let crashed = StatusPresentation::for_status(Some(SessionStatus::Crashed));
        assert!(!crashed.is_waiting);

        let unstarted = StatusPresentation::for_status(None);
        assert!(!unstarted.is_waiting);
    }

    #[test]
    fn test_attention_order() {
        let order = StatusPresentation::attention_order();
        assert!(order.len() > 0);
        // Verify waiting is first (most urgent)
        assert_eq!(
            order[0],
            SessionStatus::WaitingForInput(WaitingReason::Permission)
        );
    }

    #[test]
    fn test_rgb_to_hex_conversion() {
        // Working teal
        let hex = rgb_to_hex(0.19, 0.78, 0.64);
        assert_eq!(hex, "#30c7a3");

        // Orange waiting
        let hex = rgb_to_hex(1.0, 0.58, 0.0);
        assert_eq!(hex, "#ff9400");

        // Red crashed
        let hex = rgb_to_hex(1.0, 0.27, 0.23);
        assert_eq!(hex, "#ff453b");

        // Cyan ready
        let hex = rgb_to_hex(0.26, 0.72, 0.92);
        assert_eq!(hex, "#42b8eb");
    }
}
