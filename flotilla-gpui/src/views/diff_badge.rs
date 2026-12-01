/// Diff badge: Two-column display showing additions (green) and deletions (red).
///
/// Features:
/// - Monospace font 12pt
/// - States: loading, ready, error, stale
/// - Click to open diff detail (stubbed for MVP)
/// - Shows line counts: +X | −Y

use gpui::{prelude::*, div, Div, Text};

/// Diff statistics.
#[derive(Debug, Clone)]
pub struct DiffStats {
    pub additions: usize,
    pub deletions: usize,
}

/// Diff badge state.
#[derive(Debug, Clone, PartialEq, Eq)]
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

    /// Render the diff badge.
    pub fn render(&self) -> impl IntoElement {
        match &self.state {
            DiffState::Loading => self.render_loading(),
            DiffState::Ready(stats) => self.render_ready(stats),
            DiffState::Error(msg) => self.render_error(msg),
            DiffState::Stale => self.render_stale(),
        }
    }

    fn render_loading(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .p_x(px(8.0))
            .p_y(px(4.0))
            .rounded(px(6.0))
            .bg(gpui::rgb(0x1E, 0x1E, 0x23))
            .child(Text::new("…").size(px(12.0)).color(gpui::rgb(0xCC, 0xCC, 0xCC)))
    }

    fn render_ready(&self, stats: &DiffStats) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(0.0))
            .p_x(px(0.0))
            .p_y(px(2.0))
            .rounded(px(6.0))
            .border(px(1.0))
            .border_color(gpui::rgb(0x50, 0x50, 0x52).opacity(0.5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .h(px(20.0))
                    .p_x(px(6.0))
                    .bg(gpui::rgb(0x2E, 0x7D, 0x32).opacity(0.3)) // green background
                    .child(
                        Text::new(format!("+{}", stats.additions))
                            .size(px(12.0))
                            .font_family("JetBrains Mono")
                            .weight(gpui::FontWeight::Semibold)
                            .color(gpui::rgb(0x66, 0xBB, 0x6A)) // signal green
                    ),
            )
            .child(
                div()
                    .h(px(1.0))
                    .w(px(1.0))
                    .bg(gpui::rgb(0x50, 0x50, 0x52).opacity(0.3))
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .h(px(20.0))
                    .p_x(px(6.0))
                    .bg(gpui::rgb(0xC6, 0x28, 0x28).opacity(0.3)) // red background
                    .child(
                        Text::new(format!("−{}", stats.deletions))
                            .size(px(12.0))
                            .font_family("JetBrains Mono")
                            .weight(gpui::FontWeight::Semibold)
                            .color(gpui::rgb(0xEF, 0x53, 0x50)) // red
                    ),
            )
    }

    fn render_error(&self, msg: &str) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .p_x(px(8.0))
            .p_y(px(4.0))
            .rounded(px(6.0))
            .bg(gpui::rgb(0xC6, 0x28, 0x28).opacity(0.2))
            .child(
                Text::new(format!("Error: {}", msg))
                    .size(px(11.0))
                    .color(gpui::rgb(0xEF, 0x53, 0x50))
            )
    }

    fn render_stale(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .p_x(px(8.0))
            .p_y(px(4.0))
            .rounded(px(6.0))
            .bg(gpui::rgb(0x1E, 0x1E, 0x23).opacity(0.5))
            .child(
                Text::new("stale")
                    .size(px(11.0))
                    .color(gpui::rgb(0x99, 0x99, 0x99))
            )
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

        let error = DiffBadge::new(DiffState::Error("network error".to_string()));
        assert_eq!(error.state, DiffState::Error("network error".to_string()));

        let stale = DiffBadge::new(DiffState::Stale);
        assert_eq!(stale.state, DiffState::Stale);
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
