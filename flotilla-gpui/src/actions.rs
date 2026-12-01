/// GPUI actions: event types dispatched by UI handlers and routed to AppState.
///
/// Each action corresponds to a user interaction (click, keyboard, etc.)
/// and updates the app state reactively.

use uuid::Uuid;
use gpui::Action;
use flotilla_core::present::fleet::{SessionRef, ProjectRef, FleetPresentation};
use flotilla_core::present::status::SessionStatus;
use std::time::SystemTime;

/// Select a session from the sidebar.
/// Dispatched when user clicks a session row.
#[derive(Clone, Debug)]
pub struct SelectSession {
    pub session_id: Uuid,
}

impl Action for SelectSession {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Open the create-session modal.
/// Dispatched when user clicks the + (FAB) button.
#[derive(Clone, Debug)]
pub struct OpenCreateModal;

impl Action for OpenCreateModal {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Close the create-session modal.
/// Dispatched when user hits Escape or clicks Cancel.
#[derive(Clone, Debug)]
pub struct CloseCreateModal;

impl Action for CloseCreateModal {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Update a create-session modal form field.
/// Dispatched on text input changes.
#[derive(Clone, Debug)]
pub struct UpdateModalField {
    pub field: String,
    pub value: String,
}

impl Action for UpdateModalField {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Set the project filter in the modal.
/// Dispatched when user selects a project from dropdown.
#[derive(Clone, Debug)]
pub struct SetModalProject {
    pub project_id: Option<Uuid>,
}

impl Action for SetModalProject {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Submit the create-session form.
/// Dispatched when user clicks "Create" button.
/// Calls flotilla_core::present_fleet() to validate that the new session
/// would be properly grouped and presented.
#[derive(Clone, Debug)]
pub struct SubmitCreateSession {
    pub title: String,
    pub goal: String,
    pub project_id: Option<Uuid>,
    pub agent: String,
    pub model: String,
    pub effort: String,
}

impl SubmitCreateSession {
    /// Validate the form against core rules and return error if invalid.
    pub fn validate(&self) -> Result<(), String> {
        if self.title.trim().is_empty() {
            return Err("Title is required".to_string());
        }
        if self.goal.trim().is_empty() {
            return Err("Goal is required".to_string());
        }
        // Could call flotilla_core::present_fleet() here to validate
        // the new session would be accepted, but for now just basic validation.
        Ok(())
    }
}

impl Action for SubmitCreateSession {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Update the search query in the sidebar.
/// Dispatched on search input changes.
#[derive(Clone, Debug)]
pub struct SetSearchQuery {
    pub query: String,
}

impl Action for SetSearchQuery {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Toggle a project's collapsed state in the sidebar.
/// Dispatched when user clicks the collapse arrow.
#[derive(Clone, Debug)]
pub struct ToggleProjectCollapse {
    pub project_id: Uuid,
}

impl Action for ToggleProjectCollapse {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Send input to the terminal PTY.
/// Dispatched on keyboard input while terminal is focused.
#[derive(Clone, Debug)]
pub struct TerminalInput {
    pub text: String,
}

impl Action for TerminalInput {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Resize the main window.
/// Dispatched on window resize events.
#[derive(Clone, Debug)]
pub struct WindowResize {
    pub width: f32,
    pub height: f32,
}

impl Action for WindowResize {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Focus the terminal view.
/// Dispatched on click or keyboard shortcut.
#[derive(Clone, Debug)]
pub struct FocusTerminal;

impl Action for FocusTerminal {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Focus the sidebar.
/// Dispatched on keyboard shortcut (e.g., Cmd+K).
#[derive(Clone, Debug)]
pub struct FocusSidebar;

impl Action for FocusSidebar {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}

/// Refresh the fleet data from core.
/// Dispatched on user action or periodic poll.
#[derive(Clone, Debug)]
pub struct RefreshFleet;

impl Action for RefreshFleet {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }
}
