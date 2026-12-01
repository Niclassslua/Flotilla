/// Status badge: Colored indicator dot + label text with optional pulse animation.
///
/// Features:
/// - 8×8 colored dot
/// - 5 status colors (working, waiting, review, crashed, unstarted)
/// - Optional pulse animation on waiting (2.5s, respects reduce-motion)
/// - Sub-label for waiting reason (permission/question/plan approval)

use gpui::{prelude::*, Div, Text};
use std::time::{Duration, SystemTime};

/// Waiting reason sub-label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitingReason {
    Permission,
    Question,
    PlanApproval,
}

impl WaitingReason {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Permission => "Permission",
            Self::Question => "Question",
            Self::PlanApproval => "Plan",
        }
    }
}

/// Status color and presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusColor {
    Working,
    WaitingForInput(WaitingReason),
    ReadyForReview,
    Crashed,
    Unstarted,
}

impl StatusColor {
    fn rgb(&self) -> (f32, f32, f32) {
        match self {
            Self::Working => (0.4, 0.82, 0.88),         // signal/teal
            Self::WaitingForInput(_) => (1.0, 0.59, 0.0), // orange
            Self::ReadyForReview => (0.04, 0.52, 1.0),  // cyan
            Self::Crashed => (0.94, 0.33, 0.31),        // red
            Self::Unstarted => (0.6, 0.6, 0.6),         // muted
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::WaitingForInput(reason) => reason.label(),
            Self::ReadyForReview => "Ready",
            Self::Crashed => "Crashed",
            Self::Unstarted => "Idle",
        }
    }

    fn should_pulse(&self) -> bool {
        matches!(self, Self::WaitingForInput(_))
    }
}

/// Status badge state.
#[derive(Debug, Clone)]
pub struct StatusBadge {
    pub status: StatusColor,
    pub reduce_motion: bool,
}

impl StatusBadge {
    pub fn new(status: StatusColor) -> Self {
        Self {
            status,
            reduce_motion: false,
        }
    }

    pub fn with_reduce_motion(mut self, reduce_motion: bool) -> Self {
        self.reduce_motion = reduce_motion;
        self
    }

    /// Render: dot + label, with optional pulse animation.
    pub fn render(&self) -> impl IntoElement {
        let (r, g, b) = self.status.rgb();
        let color = gpui::Rgba::new((r * 255.0) as u8 as f32 / 255.0, (g * 255.0) as u8 as f32 / 255.0, (b * 255.0 as f32 / 255.0, 1.0) as u8,
        );

        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                if self.status.should_pulse() && !self.reduce_motion {
                    self.render_pulsing_dot(color).into()
                } else {
                    self.render_static_dot(color).into()
                },
            )
            .child(
                Text::new(self.status.label())
                    .size(px(10.0))
                    .color(color),
            )
    }

    fn render_static_dot(&self, color: gpui::Rgba) -> impl IntoElement {
        div()
            .w(px(8.0))
            .h(px(8.0))
            .rounded_full()
            .bg(color)
    }

    fn render_pulsing_dot(&self, color: gpui::Rgba) -> impl IntoElement {
        // Pulse animation: 2.5s cycle (opacity 1.0 → 0.5 → 1.0)
        // In a full GPUI implementation, this would use gpui::Animation.
        // For now, we render the base dot with a placeholder for animation.

        div()
            .w(px(8.0))
            .h(px(8.0))
            .rounded_full()
            .bg(color)
            .opacity(1.0) // Would animate between 1.0 and 0.5 over 2.5s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_status_colors() {
        let working = StatusColor::Working;
        assert_eq!(working.label(), "Working");
        assert!(!working.should_pulse());

        let waiting = StatusColor::WaitingForInput(WaitingReason::Permission);
        assert_eq!(waiting.label(), "Permission");
        assert!(waiting.should_pulse());

        let ready = StatusColor::ReadyForReview;
        assert_eq!(ready.label(), "Ready");
        assert!(!ready.should_pulse());

        let crashed = StatusColor::Crashed;
        assert_eq!(crashed.label(), "Crashed");
        assert!(!crashed.should_pulse());

        let idle = StatusColor::Unstarted;
        assert_eq!(idle.label(), "Idle");
        assert!(!idle.should_pulse());
    }

    #[test]
    fn test_waiting_reasons() {
        assert_eq!(WaitingReason::Permission.label(), "Permission");
        assert_eq!(WaitingReason::Question.label(), "Question");
        assert_eq!(WaitingReason::PlanApproval.label(), "Plan");
    }

    #[test]
    fn test_reduce_motion() {
        let badge = StatusBadge::new(StatusColor::WaitingForInput(WaitingReason::Permission));
        assert!(!badge.reduce_motion);

        let badge_no_motion = badge.with_reduce_motion(true);
        assert!(badge_no_motion.reduce_motion);
    }
}
