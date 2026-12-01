/// Session view: Terminal + header bar with session metadata and controls.
///
/// Layout:
/// - Header bar: status badge, title, agent/model/effort, action buttons
/// - Terminal grid area (alacritty_terminal emulator)
/// - Scrollbar on right side
/// - Focus and keyboard handling
///
/// Connects to core session state and updates on status changes.

use gpui::prelude::*;
use uuid::Uuid;
use serde::{Deserialize, Serialize};
use flotilla_core::present::status::StatusPresentation;
use flotilla_core::present::fleet::SessionRef;

const HEADER_HEIGHT: f32 = 44.0;
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT_MULTIPLIER: f32 = 1.2;

/// Agent/provider identification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentKind {
    ClaudeCode,
    CodexCLI,
    OpenCode,
    Antigravity,
}

impl AgentKind {
    fn display_name(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::CodexCLI => "Codex CLI",
            Self::OpenCode => "OpenCode",
            Self::Antigravity => "Antigravity",
        }
    }
}

/// Effort level tint indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentEffort {
    Low,
    Medium,
    High,
    XHigh,
}

impl AgentEffort {
    fn display_name(&self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::XHigh => "Very High",
        }
    }

    fn color(&self) -> (u8, u8, u8) {
        match self {
            Self::Low => (153, 153, 153),    // muted
            Self::Medium => (255, 152, 0),   // orange
            Self::High => (255, 152, 0),     // orange
            Self::XHigh => (255, 152, 0),    // orange
        }
    }
}

/// Session metadata for header display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMetadata {
    pub id: Uuid,
    pub title: String,
    pub agent: AgentKind,
    pub model: Option<String>,
    pub effort: Option<AgentEffort>,
    pub status: SessionStatusBadge,
}

/// Status badge state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionStatusBadge {
    Working,
    WaitingForInput(WaitingReason),
    ReadyForReview,
    Crashed,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitingReason {
    Permission,
    Question,
    PlanApproval,
}

impl WaitingReason {
    fn display_name(&self) -> &'static str {
        match self {
            Self::Permission => "Needs Permission",
            Self::Question => "Needs Answer",
            Self::PlanApproval => "Plan Ready",
        }
    }
}

/// Terminal state: grid content, cursor position, focus.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalState {
    pub cols: usize,
    pub rows: usize,
    pub content: Vec<Vec<char>>,
    pub cursor_x: usize,
    pub cursor_y: usize,
    pub is_focused: bool,
    pub scrollback_offset: usize,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            cols: 80,
            rows: 24,
            content: vec![vec![' '; 80]; 24],
            cursor_x: 0,
            cursor_y: 0,
            is_focused: true,
            scrollback_offset: 0,
        }
    }
}

/// Focus ring for keyboard navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusRing {
    Sidebar,
    Terminal,
    ActionButtons,
}

/// Session view: combines header and terminal.
/// Accepts SessionRef from core and renders using StatusPresentation.
pub struct SessionView {
    metadata: SessionMetadata,
    terminal: TerminalState,
    focus_ring: FocusRing,
    // Core session data for status presentation
    session_ref: Option<SessionRef>,
}

impl SessionView {
    pub fn new(metadata: SessionMetadata) -> Self {
        Self {
            metadata,
            terminal: TerminalState::default(),
            focus_ring: FocusRing::Terminal,
            session_ref: None,
        }
    }

    /// Set the core SessionRef to use StatusPresentation colors/label/glyph from core.
    pub fn with_session_ref(mut self, session_ref: SessionRef) -> Self {
        self.session_ref = Some(session_ref);
        self
    }

    pub fn with_terminal_state(mut self, terminal: TerminalState) -> Self {
        self.terminal = terminal;
        self
    }

    /// Tab: cycle focus through sidebar → terminal → buttons → sidebar.
    pub fn cycle_focus_forward(&mut self) {
        self.focus_ring = match self.focus_ring {
            FocusRing::Sidebar => FocusRing::Terminal,
            FocusRing::Terminal => FocusRing::ActionButtons,
            FocusRing::ActionButtons => FocusRing::Sidebar,
        };
    }

    /// Shift+Tab: reverse cycle.
    pub fn cycle_focus_backward(&mut self) {
        self.focus_ring = match self.focus_ring {
            FocusRing::Sidebar => FocusRing::ActionButtons,
            FocusRing::Terminal => FocusRing::Sidebar,
            FocusRing::ActionButtons => FocusRing::Terminal,
        };
    }

    /// Escape: return focus to sidebar if not already there.
    pub fn focus_sidebar(&mut self) {
        self.focus_ring = FocusRing::Sidebar;
    }

    /// Forward input to PTY if terminal is focused.
    pub fn forward_to_pty_if_focused(&self, input: char) -> bool {
        matches!(self.focus_ring, FocusRing::Terminal)
    }

    /// Current focus region.
    pub fn current_focus(&self) -> FocusRing {
        self.focus_ring
    }

    /// Render the entire session view: header + terminal.
    pub fn render(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .h_full()
            .w_full()
            .bg(gpui::rgb(0x0A, 0x0A, 0x0C)) // terminal canvas
            .child(self.render_header_bar())
            .child(self.render_terminal_area())
    }

    fn render_header_bar(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .h(px(HEADER_HEIGHT))
            .p_x(px(12.0))
            .p_y(px(8.0))
            .bg(gpui::rgb(0x16, 0x16, 0x1A)) // surface
            .border_b(px(0.5))
            .border_color(gpui::rgb(0x50, 0x50, 0x52).opacity(0.75)) // separator
            .child(self.render_status_badge())
            .child(self.render_title_and_metadata())
            .child(self.render_actions())
    }

    fn render_status_badge(&self) -> impl IntoElement {
        // If we have a core SessionRef, use StatusPresentation from core.
        // Otherwise fall back to SessionStatusBadge enum.
        let (color, label, semantic) = if let Some(session_ref) = &self.session_ref {
            let presentation = StatusPresentation::for_status(Some(session_ref.status));
            let (r, g, b) = presentation.color_dark;
            let color_rgb = gpui::rgb(
                (r * 255.0) as u8,
                (g * 255.0) as u8,
                (b * 255.0) as u8,
            );
            (color_rgb, presentation.label, presentation.glyph)
        } else {
            match &self.metadata.status {
                SessionStatusBadge::Working => (
                    gpui::rgb(0x4D, 0xD0, 0xE1),
                    "Working",
                    "gearshape.2",
                ),
                SessionStatusBadge::WaitingForInput(reason) => (
                    gpui::rgb(0xFF, 0x98, 0x00),
                    reason.display_name(),
                    "lock.open",
                ),
                SessionStatusBadge::ReadyForReview => (
                    gpui::rgb(0x0A, 0x84, 0xFF),
                    "Ready",
                    "checkmark.circle",
                ),
                SessionStatusBadge::Crashed => (
                    gpui::rgb(0xEF, 0x53, 0x50),
                    "Crashed",
                    "xmark.octagon",
                ),
                SessionStatusBadge::Idle => (
                    gpui::rgb(0x99, 0x99, 0x99),
                    "Idle",
                    "circle.dotted",
                ),
            }
        };

        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .accessible(|a| a.label(format!("Status: {}", label)))
            .child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded_full()
                    .bg(color)
            )
            .child(
                Text::new(label)
                    .size(px(10.0))
                    .color(color)
            )
    }

    fn render_title_and_metadata(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(2.0))
            .child(
                Text::new(&self.metadata.title)
                    .size(px(14.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xFF, 0xFF, 0xFF))
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Text::new(self.metadata.agent.display_name())
                            .size(px(11.0))
                            .color(gpui::rgb(0xCC, 0xCC, 0xCC))
                    )
                    .child_if(
                        self.metadata.model.is_some(),
                        Text::new(
                            self.metadata
                                .model
                                .clone()
                                .unwrap_or_default(),
                        )
                        .size(px(11.0))
                        .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
                    )
                    .child_if(
                        self.metadata.effort.is_some(),
                        {
                            let effort = self.metadata.effort.unwrap();
                            let (r, g, b) = effort.color();
                            Text::new(effort.display_name())
                                .size(px(11.0))
                                .color(gpui::rgb(r, g, b))
                        }
                    )
            )
    }

    fn render_actions(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .accessible(|a| {
                        a.label("Settings button")
                            .role(gpui::AccessibilityRole::Button)
                    })
                    .child(
                        Text::new("⚙")
                            .size(px(16.0))
                            .color(gpui::rgb(0xCC, 0xCC, 0xCC))
                    )
            )
    }

    fn render_terminal_area(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .bg(gpui::rgb(0x0A, 0x0A, 0x0C))
            .p(px(8.0))
            .gap(px(0.0))
            .child(self.render_terminal_grid())
            .child(self.render_scrollbar())
    }

    fn render_terminal_grid(&self) -> impl IntoElement {
        let line_height = FONT_SIZE * LINE_HEIGHT_MULTIPLIER;
        let char_width = FONT_SIZE * 0.6;
        let is_focused = matches!(self.focus_ring, FocusRing::Terminal);

        div()
            .flex()
            .flex_col()
            .flex_1()
            .font_family("JetBrains Mono")
            .gap(px(0.0))
            .overflow_hidden()
            .border_if(is_focused, px(1.0))
            .border_color_if(is_focused, gpui::rgb(0x4D, 0xD0, 0xE1)) // teal focus ring
            .accessible(|a| {
                a.label("Terminal output")
                    .role(gpui::AccessibilityRole::Log)
            })
            .children(self.terminal.content.iter().enumerate().map(|(row_idx, row)| {
                div()
                    .flex()
                    .h(px(line_height))
                    .children(row.iter().enumerate().map(|(col_idx, &ch)| {
                        let is_cursor = col_idx == self.terminal.cursor_x
                            && row_idx == self.terminal.cursor_y;
                        let bg = if is_cursor {
                            gpui::rgb(0xFF, 0xFF, 0xFF).opacity(0.3)
                        } else {
                            gpui::rgb(0x0A, 0x0A, 0x0C)
                        };

                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(char_width))
                            .h_full()
                            .bg(bg)
                            .child(
                                Text::new(ch.to_string())
                                    .size(px(FONT_SIZE))
                                    .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                            )
                    }))
            }))
    }

    fn render_scrollbar(&self) -> impl IntoElement {
        div()
            .w(px(12.0))
            .h_full()
            .bg(gpui::rgb(0x1E, 0x1E, 0x23).opacity(0.5))
            .rounded(px(6.0))
    }
}
