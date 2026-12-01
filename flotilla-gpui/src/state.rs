/// Flotilla GPUI app state: reactive session and sidebar management.
///
/// Uses GPUI's `Model` trait for change tracking and view invalidation.
/// All mutations go through explicit update methods for testability.

use uuid::Uuid;
use std::collections::HashSet;
use serde::{Deserialize, Serialize};

use crate::views::{SessionDisplayData, ProjectDisplayData, SidebarState};
use flotilla_core::present::fleet::FleetPresentation;

/// App-level state: single selected session, sidebar filters, modal open/closed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    pub current_session_id: Option<Uuid>,
    pub sidebar_items: Vec<ProjectDisplayData>,
    pub general_sessions: Vec<SessionDisplayData>,
    pub sidebar_state: SidebarState,
    pub modal_open: bool,
    pub modal_title: String,
    pub modal_goal: String,
    pub modal_project: Option<Uuid>,
    pub modal_agent: String,
    pub modal_model: String,
    pub modal_effort: String,
    #[serde(skip)]
    pub fleet_presentation: FleetPresentation,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            current_session_id: None,
            sidebar_items: Vec::new(),
            general_sessions: Vec::new(),
            sidebar_state: SidebarState::default(),
            modal_open: false,
            modal_title: String::new(),
            modal_goal: String::new(),
            modal_project: None,
            modal_agent: "Claude Code".to_string(),
            modal_model: "opus".to_string(),
            modal_effort: "medium".to_string(),
            fleet_presentation: FleetPresentation {
                waiting: vec![],
                ready_for_review: vec![],
                crashed: vec![],
                working: vec![],
                dock_badge_label: None,
            },
        }
    }
}

impl AppState {
    /// Create a new app state with projects, sessions, and fleet grouping from core.
    pub fn new(
        projects: Vec<ProjectDisplayData>,
        sessions: Vec<SessionDisplayData>,
        fleet_presentation: FleetPresentation,
    ) -> Self {
        Self {
            sidebar_items: projects,
            general_sessions: sessions,
            fleet_presentation,
            ..Default::default()
        }
    }

    /// Select a session by ID; updates the main view.
    pub fn select_session(&mut self, session_id: Uuid) {
        self.current_session_id = Some(session_id);
        self.sidebar_state.select_session(session_id);
    }

    /// Get the currently selected session, if any.
    pub fn selected_session(&self) -> Option<&SessionDisplayData> {
        self.current_session_id
            .and_then(|id| {
                self.general_sessions.iter().find(|s| s.id == id)
                    .or_else(|| {
                        self.sidebar_items.iter()
                            .flat_map(|p| {
                                self.general_sessions.iter()
                                    .filter(move |s| s.id == id)
                            })
                            .next()
                    })
            })
    }

    /// Update the search query and filter sessions.
    pub fn set_search_query(&mut self, query: String) {
        self.sidebar_state.set_search_query(query);
    }

    /// Toggle a project's collapsed state.
    pub fn toggle_project(&mut self, project_id: Uuid) {
        self.sidebar_state.toggle_project_collapse(project_id);
    }

    /// Open the create-session modal.
    pub fn open_create_modal(&mut self) {
        self.modal_open = true;
        self.modal_title.clear();
        self.modal_goal.clear();
        self.modal_project = None;
        self.modal_agent = "Claude Code".to_string();
        self.modal_model = "opus".to_string();
        self.modal_effort = "medium".to_string();
    }

    /// Close the modal.
    pub fn close_modal(&mut self) {
        self.modal_open = false;
    }

    /// Update a modal field.
    pub fn set_modal_field(&mut self, field: &str, value: String) {
        match field {
            "title" => self.modal_title = value,
            "goal" => self.modal_goal = value,
            "agent" => self.modal_agent = value,
            "model" => self.modal_model = value,
            "effort" => self.modal_effort = value,
            _ => {}
        }
    }

    /// Set the project filter in the modal.
    pub fn set_modal_project(&mut self, project_id: Option<Uuid>) {
        self.modal_project = project_id;
    }

    /// Get the create-session form state as a struct for validation/submission.
    pub fn modal_form(&self) -> CreateSessionForm {
        CreateSessionForm {
            title: self.modal_title.clone(),
            goal: self.modal_goal.clone(),
            project_id: self.modal_project,
            agent: self.modal_agent.clone(),
            model: self.modal_model.clone(),
            effort: self.modal_effort.clone(),
        }
    }

    /// Validate the form; return error message if invalid.
    pub fn validate_form(&self) -> Result<(), String> {
        if self.modal_title.trim().is_empty() {
            return Err("Title is required".to_string());
        }
        if self.modal_goal.trim().is_empty() {
            return Err("Goal is required".to_string());
        }
        Ok(())
    }
}

/// Create-session form data for submission to core::present_fleet().
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionForm {
    pub title: String,
    pub goal: String,
    pub project_id: Option<Uuid>,
    pub agent: String,
    pub model: String,
    pub effort: String,
}
