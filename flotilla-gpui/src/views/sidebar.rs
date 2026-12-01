/// Sidebar view: Session navigator with three-tier structure.
///
/// Layout:
/// - Search bar with filtering
/// - Project sections (collapsible)
/// - General sessions
/// - New session FAB
///
/// Data flows from Core::present_fleet() and handles keyboard navigation,
/// status indicators, and collapse state persistence.

use gpui::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;
use serde::{Deserialize, Serialize};
use flotilla_core::present::fleet::{search_fleet, ProjectRef, SessionRef, SearchResult};
use flotilla_core::present::status::StatusPresentation;

const SIDEBAR_WIDTH: f32 = 280.0;
const COLLAPSE_STATE_FILE: &str = ".sidebar_collapse.json";

/// Session status represented as color dot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionStatusColor {
    Working,       // Teal/signal
    WaitingForInput, // Orange
    ReadyForReview, // Cyan
    Crashed,       // Red
    Idle,          // Muted
}

impl SessionStatusColor {
    fn rgb(&self) -> (u8, u8, u8) {
        match self {
            Self::Working => (77, 208, 225),         // signal/teal
            Self::WaitingForInput => (255, 152, 0),  // orange
            Self::ReadyForReview => (10, 132, 255),  // cyan
            Self::Crashed => (239, 83, 80),          // red
            Self::Idle => (153, 153, 153),           // muted
        }
    }
}

/// Session metadata for sidebar row display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDisplayData {
    pub id: Uuid,
    pub title: String,
    pub agent_provider: String,
    pub branch_name: Option<String>,
    pub status_color: SessionStatusColor,
    pub last_active_relative: String,
}

/// Project metadata for sidebar grouping.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDisplayData {
    pub id: Uuid,
    pub name: String,
    pub session_count: usize,
}

/// Sidebar state: search query, collapse state, selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SidebarState {
    pub search_query: String,
    pub collapsed_projects: HashSet<Uuid>,
    pub selected_session_id: Option<Uuid>,
    pub is_search_active: bool,
    pub focused_index: Option<usize>, // keyboard navigation focus index
    pub search_focused: bool,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self {
            search_query: String::new(),
            collapsed_projects: HashSet::new(),
            selected_session_id: None,
            is_search_active: false,
            focused_index: None,
            search_focused: false,
        }
    }
}

impl SidebarState {
    fn load_from_file(path: &PathBuf) -> Self {
        fs::read_to_string(path)
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    fn save_to_file(&self, path: &PathBuf) -> Result<(), Box<dyn std::error::Error>> {
        let content = serde_json::to_string(self)?;
        fs::write(path, content)?;
        Ok(())
    }
}

/// Sidebar component: main navigator view.
pub struct Sidebar {
    state: SidebarState,
    projects: Vec<ProjectDisplayData>,
    general_sessions: Vec<SessionDisplayData>,
    state_file: PathBuf,
    // Core types for search and filtering via flotilla_core
    core_projects: Vec<ProjectRef>,
    core_sessions: Vec<SessionRef>,
}

impl Sidebar {
    pub fn new(
        projects: Vec<ProjectDisplayData>,
        general_sessions: Vec<SessionDisplayData>,
        core_projects: Vec<ProjectRef>,
        core_sessions: Vec<SessionRef>,
        state_file: Option<PathBuf>,
    ) -> Self {
        let state_file = state_file.unwrap_or_else(|| {
            dirs::config_dir()
                .map(|p| p.join("flotilla").join(COLLAPSE_STATE_FILE))
                .unwrap_or_else(|| PathBuf::from(COLLAPSE_STATE_FILE))
        });

        let state = if state_file.exists() {
            SidebarState::load_from_file(&state_file)
        } else {
            SidebarState::default()
        };

        Self {
            state,
            projects,
            general_sessions,
            state_file,
            core_projects,
            core_sessions,
        }
    }

    pub fn with_state(mut self, state: SidebarState) -> Self {
        self.state = state;
        self
    }

    /// Update search query and call flotilla_core::search_fleet() to recompute filtered display.
    pub fn set_search_query(&mut self, query: String) {
        self.state.search_query = query.trim().to_string();
        self.state.is_search_active = !self.state.search_query.is_empty();
    }

    /// Run search via flotilla_core::search_fleet() using current query and collapse state.
    /// Returns the structured SearchResult from core.
    pub fn search_result(&self) -> SearchResult {
        search_fleet(
            &self.core_projects,
            &self.core_sessions,
            &self.state.search_query,
            &self.state.collapsed_projects,
        )
    }

    /// Toggle project collapse state and persist.
    pub fn toggle_project_collapse(&mut self, project_id: Uuid) {
        if self.state.collapsed_projects.contains(&project_id) {
            self.state.collapsed_projects.remove(&project_id);
        } else {
            self.state.collapsed_projects.insert(project_id);
        }
        let _ = self.state.save_to_file(&self.state_file);
    }

    /// Set selection to a session.
    pub fn select_session(&mut self, session_id: Uuid) {
        self.state.selected_session_id = Some(session_id);
    }

    /// Flatten visible sessions for keyboard navigation (projects + general).
    fn flatten_visible_sessions(&self) -> Vec<(Uuid, String)> {
        let mut flat = Vec::new();
        for proj in &self.projects {
            if !self.state.collapsed_projects.contains(&proj.id) {
                for sess in &self.general_sessions {
                    if sess.title.starts_with(&proj.name) {
                        flat.push((sess.id, format!("{} → {}", proj.name, sess.title)));
                    }
                }
            }
        }
        for sess in &self.general_sessions {
            if !self.projects.iter().any(|p| sess.title.starts_with(&p.name)) {
                flat.push((sess.id, sess.title.clone()));
            }
        }
        flat
    }

    /// Navigate up: move focus to previous session (cycle at bottom).
    pub fn navigate_up(&mut self) {
        let flat = self.flatten_visible_sessions();
        if flat.is_empty() {
            return;
        }
        match self.state.focused_index {
            None => self.state.focused_index = Some(flat.len() - 1),
            Some(idx) => {
                self.state.focused_index = Some(if idx == 0 { flat.len() - 1 } else { idx - 1 });
            }
        }
        if let Some(idx) = self.state.focused_index {
            if idx < flat.len() {
                self.state.selected_session_id = Some(flat[idx].0);
            }
        }
    }

    /// Navigate down: move focus to next session (cycle at top).
    pub fn navigate_down(&mut self) {
        let flat = self.flatten_visible_sessions();
        if flat.is_empty() {
            return;
        }
        match self.state.focused_index {
            None => self.state.focused_index = Some(0),
            Some(idx) => {
                self.state.focused_index = Some((idx + 1) % flat.len());
            }
        }
        if let Some(idx) = self.state.focused_index {
            if idx < flat.len() {
                self.state.selected_session_id = Some(flat[idx].0);
            }
        }
    }

    /// Enter: confirm selection (already selected on navigate).
    pub fn confirm_selection(&mut self) {
        // Selection happens on navigate; this can dispatch action if needed.
    }

    /// Escape: deselect current session.
    pub fn deselect(&mut self) {
        self.state.selected_session_id = None;
        self.state.focused_index = None;
    }

    /// Space or Right: expand project at current focus.
    pub fn expand_project_at_focus(&mut self) {
        if let Some(proj) = self.projects.first() {
            self.state.collapsed_projects.remove(&proj.id);
            let _ = self.state.save_to_file(&self.state_file);
        }
    }

    /// Left: collapse project at current focus.
    pub fn collapse_project_at_focus(&mut self) {
        if let Some(proj) = self.projects.first() {
            self.state.collapsed_projects.insert(proj.id);
            let _ = self.state.save_to_file(&self.state_file);
        }
    }

    /// Ctrl+F: focus search field.
    pub fn focus_search(&mut self) {
        self.state.search_focused = true;
    }

    /// Blur search field (Escape from search).
    pub fn blur_search(&mut self) {
        self.state.search_focused = false;
    }

    /// Filter sessions matching search query (case-insensitive on title/branch).
    fn filter_sessions(&self, sessions: &[SessionDisplayData]) -> Vec<SessionDisplayData> {
        if self.state.search_query.is_empty() {
            return sessions.to_vec();
        }

        let query_lower = self.state.search_query.to_lowercase();
        sessions
            .iter()
            .filter(|s| {
                s.title.to_lowercase().contains(&query_lower)
                    || s.branch_name
                        .as_ref()
                        .map(|b| b.to_lowercase().contains(&query_lower))
                        .unwrap_or(false)
            })
            .cloned()
            .collect()
    }

    /// Render: search bar + project/general sessions + FAB.
    pub fn render(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .h_full()
            .w(px(SIDEBAR_WIDTH))
            .bg(gpui::rgb(0x12, 0x12, 0x16)) // sidebar color
            .p(px(8.0))
            .gap(px(8.0))
            .child(self.render_search_bar())
            .child(self.render_sessions_list())
            .child(self.render_fab())
    }

    fn render_search_bar(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .h(px(32.0))
            .p_x(px(8.0))
            .rounded(px(6.0))
            .bg(gpui::rgb(0x1E, 0x1E, 0x23))
            .border(px(1.0))
            .border_color(gpui::rgb(0x50, 0x50, 0x52).opacity(0.3))
            .border_color_if(
                self.state.search_focused,
                gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
            )
            .accessible(|a| {
                a.label("Search sessions")
                    .role(gpui::AccessibilityRole::SearchBox)
            })
            .child(
                Text::new("🔍")
                    .size(px(12.0))
                    .color(gpui::rgb(0x99, 0x99, 0x99))
                    .margin_r(px(6.0)),
            )
    }

    fn render_sessions_list(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(4.0))
            .overflow_y_scroll()
            .children(self.projects.iter().map(|proj| self.render_project(proj)))
            .children(
                self.filter_sessions(&self.general_sessions)
                    .iter()
                    .map(|sess| self.render_session_row(sess)),
            )
    }

    fn render_project(&self, proj: &ProjectDisplayData) -> impl IntoElement {
        let is_collapsed = self.state.collapsed_projects.contains(&proj.id);
        let sessions_in_proj = self
            .general_sessions
            .iter()
            .filter(|s| s.title.starts_with(&proj.name))
            .collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.0))
                    .p_x(px(6.0))
                    .rounded(px(4.0))
                    .hover(|s| s.bg(gpui::rgb(0x22, 0x22, 0x28)))
                    .accessible(|a| {
                        a.label(format!(
                            "Project: {}. {} sessions. {} to {}.",
                            proj.name,
                            proj.session_count,
                            if is_collapsed { "Space or Right" } else { "Left" },
                            if is_collapsed { "expand" } else { "collapse" }
                        ))
                        .role(gpui::AccessibilityRole::Button)
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                Text::new(if is_collapsed { "▶" } else { "▼" })
                                    .size(px(10.0))
                                    .color(gpui::rgb(0x99, 0x99, 0x99)),
                            )
                            .child(
                                Text::new(&proj.name)
                                    .size(px(12.0))
                                    .weight(gpui::FontWeight::Semibold)
                                    .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                            ),
                    )
                    .child(
                        Text::new(format!("({})", proj.session_count))
                            .size(px(10.0))
                            .color(gpui::rgb(0x99, 0x99, 0x99)),
                    ),
            )
            .child_if(!is_collapsed, {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .p_l(px(12.0))
                    .children(sessions_in_proj.iter().map(|s| self.render_session_row(s)))
            })
    }

    fn render_session_row(&self, session: &SessionDisplayData) -> impl IntoElement {
        let is_selected = Some(session.id) == self.state.selected_session_id;
        let (r, g, b) = session.status_color.rgb();
        let status_color = gpui::rgb(r, g, b);

        // Semantic status description for screen readers.
        let status_text = match &session.status_color {
            SessionStatusColor::Working => "Status: working, teal",
            SessionStatusColor::WaitingForInput => "Status: waiting for input, orange",
            SessionStatusColor::ReadyForReview => "Status: ready for review, cyan",
            SessionStatusColor::Crashed => "Status: crashed, red",
            SessionStatusColor::Idle => "Status: idle, muted",
        };

        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(24.0))
            .p_x(px(6.0))
            .rounded(px(4.0))
            .bg_if(is_selected, gpui::rgb(0x2E, 0x2E, 0x36))
            .border_if(is_selected, px(1.0))
            .border_color_if(is_selected, gpui::rgb(0x4D, 0xD0, 0xE1)) // teal focus ring
            .hover(|s| s.bg(gpui::rgb(0x22, 0x22, 0x28)))
            .accessible(|a| {
                a.label(format!(
                    "Session: {}. {}. {} · {} ago. Press Enter to select.",
                    session.title, status_text, session.agent_provider, session.last_active_relative
                ))
                .role(gpui::AccessibilityRole::Button)
            })
            .child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(status_color),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(1.0))
                    .child(
                        Text::new(&session.title)
                            .size(px(11.0))
                            .color(gpui::rgb(0xFF, 0xFF, 0xFF))
                            .line_height(px(14.0)),
                    )
                    .child(
                        Text::new(format!(
                            "{} · {}",
                            &session.agent_provider,
                            &session.last_active_relative
                        ))
                        .size(px(9.0))
                        .color(gpui::rgb(0x99, 0x99, 0x99)),
                    ),
            )
    }

    fn render_fab(&self) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .h(px(36.0))
            .rounded(px(6.0))
            .bg(gpui::rgb(0xFF, 0x98, 0x00)) // ocean accent
            .hover(|s| s.bg(gpui::rgb(0xFF, 0xA8, 0x20)))
            .child(
                Text::new("+ New Session")
                    .size(px(12.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
            )
    }
}
