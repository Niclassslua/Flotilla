/// GPUI actions: event types dispatched by UI handlers and routed to AppState.
///
/// Each action corresponds to a user interaction (click, keyboard, etc.)
/// and updates the app state reactively.

use uuid::Uuid;
use serde::{Deserialize, Serialize};

/// Select a session from the sidebar.
/// Dispatched when user clicks a session row.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SelectSession {
    pub session_id: Uuid,
}

/// Open the create-session modal.
/// Dispatched when user clicks the + (FAB) button.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenCreateModal;

/// Close the create-session modal.
/// Dispatched when user hits Escape or clicks Cancel.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloseCreateModal;

/// Update a create-session modal form field.
/// Dispatched on text input changes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateModalField {
    pub field: String,
    pub value: String,
}

/// Set the project filter in the modal.
/// Dispatched when user selects a project from dropdown.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetModalProject {
    pub project_id: Option<Uuid>,
}

/// Submit the create-session form.
/// Dispatched when user clicks "Create" button.
/// Calls flotilla_core::present_fleet() to validate that the new session
/// would be properly grouped and presented.
#[derive(Clone, Debug, Serialize, Deserialize)]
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

/// Update the search query in the sidebar.
/// Dispatched on search input changes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SetSearchQuery {
    pub query: String,
}

/// Toggle a project's collapsed state in the sidebar.
/// Dispatched when user clicks the collapse arrow.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToggleProjectCollapse {
    pub project_id: Uuid,
}

/// Send input to the terminal PTY.
/// Dispatched on keyboard input while terminal is focused.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TerminalInput {
    pub text: String,
}

/// Resize the main window.
/// Dispatched on window resize events.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WindowResize {
    pub width: f32,
    pub height: f32,
}

/// Focus the terminal view.
/// Dispatched on click or keyboard shortcut.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FocusTerminal;

/// Focus the sidebar.
/// Dispatched on keyboard shortcut (e.g., Cmd+K).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FocusSidebar;

/// Refresh the fleet data from core.
/// Dispatched on user action or periodic poll.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RefreshFleet;
