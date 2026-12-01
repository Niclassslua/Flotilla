/// Create session modal: Form for launching new sessions.
///
/// Layout:
/// - Modal overlay with centered form
/// - Fields: title, goal, project, agent, model, effort
/// - Validation: title required
/// - Submit/Cancel buttons
///
/// Integrates with core to validate and create sessions.

use gpui::prelude::*;
use uuid::Uuid;
use serde::{Deserialize, Serialize};

const MODAL_WIDTH: f32 = 420.0;
const FIELD_HEIGHT: f32 = 32.0;
const GAP: f32 = 12.0;

/// Session creation form state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionForm {
    pub title: String,
    pub goal: String,
    pub project_id: Option<Uuid>,
    pub agent: String, // "Claude Code", "Codex CLI", etc.
    pub model: Option<String>,
    pub effort: Option<String>, // "low", "medium", "high", "xhigh"
    pub title_error: Option<String>,
    pub focused_field: FormField, // keyboard focus tracking
}

/// Form field focus for Tab navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormField {
    Title,
    Goal,
    Project,
    Agent,
    Model,
    Effort,
    CancelButton,
    CreateButton,
}

impl Default for CreateSessionForm {
    fn default() -> Self {
        Self {
            title: String::new(),
            goal: String::new(),
            project_id: None,
            agent: "Claude Code".to_string(),
            model: None,
            effort: Some("medium".to_string()),
            title_error: None,
            focused_field: FormField::Title,
        }
    }
}

impl CreateSessionForm {
    /// Validate form state. Returns true if valid.
    pub fn validate(&mut self) -> bool {
        if self.title.trim().is_empty() {
            self.title_error = Some("Title is required".to_string());
            false
        } else {
            self.title_error = None;
            true
        }
    }

    /// Set title and clear error if present.
    pub fn set_title(&mut self, title: String) {
        self.title = title;
        self.title_error = None;
    }

    /// Set goal text.
    pub fn set_goal(&mut self, goal: String) {
        self.goal = goal;
    }

    /// Set project and clear goal.
    pub fn set_project(&mut self, project_id: Option<Uuid>) {
        self.project_id = project_id;
        self.goal.clear();
    }

    /// Set agent provider.
    pub fn set_agent(&mut self, agent: String) {
        self.agent = agent;
    }

    /// Set model override.
    pub fn set_model(&mut self, model: Option<String>) {
        self.model = model;
    }

    /// Set effort level.
    pub fn set_effort(&mut self, effort: Option<String>) {
        self.effort = effort;
    }

    /// Tab: move focus to next field.
    pub fn focus_next(&mut self) {
        self.focused_field = match self.focused_field {
            FormField::Title => FormField::Goal,
            FormField::Goal => FormField::Project,
            FormField::Project => FormField::Agent,
            FormField::Agent => FormField::Model,
            FormField::Model => FormField::Effort,
            FormField::Effort => FormField::CancelButton,
            FormField::CancelButton => FormField::CreateButton,
            FormField::CreateButton => FormField::Title, // cycle
        };
    }

    /// Shift+Tab: move focus to previous field.
    pub fn focus_prev(&mut self) {
        self.focused_field = match self.focused_field {
            FormField::Title => FormField::CreateButton,
            FormField::Goal => FormField::Title,
            FormField::Project => FormField::Goal,
            FormField::Agent => FormField::Project,
            FormField::Model => FormField::Agent,
            FormField::Effort => FormField::Model,
            FormField::CancelButton => FormField::Effort,
            FormField::CreateButton => FormField::CancelButton,
        };
    }

    /// Return true if Enter should submit (when in a text field or on Create button).
    pub fn should_submit_on_enter(&self) -> bool {
        matches!(
            self.focused_field,
            FormField::Title | FormField::Goal | FormField::CreateButton
        )
    }

    /// Return true if currently in a text input field.
    pub fn is_text_input_focused(&self) -> bool {
        matches!(self.focused_field, FormField::Title | FormField::Goal)
    }
}

/// Available projects for selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectOption {
    pub id: Uuid,
    pub name: String,
}

/// Create session modal view.
pub struct CreateSessionView {
    form: CreateSessionForm,
    projects: Vec<ProjectOption>,
    is_open: bool,
}

impl CreateSessionView {
    pub fn new(projects: Vec<ProjectOption>) -> Self {
        Self {
            form: CreateSessionForm::default(),
            projects,
            is_open: true,
        }
    }

    pub fn form(&self) -> &CreateSessionForm {
        &self.form
    }

    pub fn form_mut(&mut self) -> &mut CreateSessionForm {
        &mut self.form
    }

    pub fn close(&mut self) {
        self.is_open = false;
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Handle Tab key: move focus to next field.
    pub fn handle_tab(&mut self) {
        self.form.focus_next();
    }

    /// Handle Shift+Tab: move focus to previous field.
    pub fn handle_shift_tab(&mut self) {
        self.form.focus_prev();
    }

    /// Handle Enter key: submit if valid and in appropriate field.
    pub fn handle_enter(&mut self) -> bool {
        if self.form.should_submit_on_enter() && self.form.validate() {
            return true; // Signal to submit
        }
        false
    }

    /// Handle Escape key: close without submit.
    pub fn handle_escape(&mut self) {
        self.close();
    }

    /// Render the modal.
    pub fn render(&self) -> impl IntoElement {
        if !self.is_open {
            return div().into_any_element();
        }

        div()
            .absolute()
            .inset(px(0.0))
            .bg(gpui::rgb(0, 0, 0).opacity(0.5))
            .flex()
            .items_center()
            .justify_center()
            .z_index(1000)
            .child(self.render_modal_content())
            .into_any_element()
    }

    fn render_modal_content(&self) -> impl IntoElement {
        div()
            .w(px(MODAL_WIDTH))
            .rounded(px(10.0))
            .bg(gpui::rgb(0x16, 0x16, 0x1A))
            .border(px(1.0))
            .border_color(gpui::rgb(0x50, 0x50, 0x52).opacity(0.3))
            .shadow(
                gpui::hsla(0.0, 0.0, 0.0, 0.5),
                gpui::Point::new(0.0, 10.0),
                20.0,
                20.0,
            )
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .child(self.render_header())
            .child(self.render_title_field())
            .child(self.render_goal_field())
            .child(self.render_project_select())
            .child(self.render_agent_select())
            .child(self.render_model_field())
            .child(self.render_effort_select())
            .child(self.render_buttons())
    }

    fn render_header(&self) -> impl IntoElement {
        Text::new("New Session")
            .size(px(16.0))
            .weight(gpui::FontWeight::Semibold)
            .color(gpui::rgb(0xFF, 0xFF, 0xFF))
    }

    fn render_title_field(&self) -> impl IntoElement {
        let is_focused = self.form.focused_field == FormField::Title;
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Text::new("Title *")
                    .size(px(11.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
            )
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border(px(1.0))
                    .border_color_if(
                        self.form.title_error.is_some(),
                        gpui::rgb(0xEF, 0x53, 0x50).opacity(0.5),
                    )
                    .border_color_if(
                        self.form.title_error.is_none() && !is_focused,
                        gpui::rgb(0x50, 0x50, 0x52).opacity(0.3),
                    )
                    .border_color_if(
                        is_focused,
                        gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
                    )
                    .p_x(px(8.0))
                    .flex()
                    .items_center()
                    .accessible(|a| {
                        a.label("Session title. Required field.")
                            .role(gpui::AccessibilityRole::TextBox)
                    })
                    .child(
                        Text::new(&self.form.title)
                            .size(px(12.0))
                            .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
            .child_if(self.form.title_error.is_some(), {
                Text::new(self.form.title_error.as_ref().unwrap())
                    .size(px(10.0))
                    .color(gpui::rgb(0xEF, 0x53, 0x50))
            })
    }

    fn render_goal_field(&self) -> impl IntoElement {
        let is_focused = self.form.focused_field == FormField::Goal;
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Text::new("Goal")
                    .size(px(11.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
            )
            .child(
                div()
                    .h(px(60.0))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border(px(1.0))
                    .border_color_if(
                        !is_focused,
                        gpui::rgb(0x50, 0x50, 0x52).opacity(0.3),
                    )
                    .border_color_if(
                        is_focused,
                        gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
                    )
                    .p(px(8.0))
                    .accessible(|a| {
                        a.label("Session goal. Optional field.")
                            .role(gpui::AccessibilityRole::TextBox)
                    })
                    .child(
                        Text::new(&self.form.goal)
                            .size(px(12.0))
                            .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
    }

    fn render_project_select(&self) -> impl IntoElement {
        let is_focused = self.form.focused_field == FormField::Project;
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Text::new("Project (Optional)")
                    .size(px(11.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
            )
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border(px(1.0))
                    .border_color_if(
                        !is_focused,
                        gpui::rgb(0x50, 0x50, 0x52).opacity(0.3),
                    )
                    .border_color_if(
                        is_focused,
                        gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
                    )
                    .p_x(px(8.0))
                    .flex()
                    .items_center()
                    .accessible(|a| {
                        a.label("Project selection. Optional.")
                            .role(gpui::AccessibilityRole::ComboBox)
                    })
                    .child(
                        Text::new(
                            self.form
                                .project_id
                                .and_then(|id| {
                                    self.projects.iter().find(|p| p.id == id).map(|p| p.name.clone())
                                })
                                .unwrap_or_else(|| "– None –".to_string()),
                        )
                        .size(px(12.0))
                        .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
    }

    fn render_agent_select(&self) -> impl IntoElement {
        let is_focused = self.form.focused_field == FormField::Agent;
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Text::new("Agent")
                    .size(px(11.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
            )
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border(px(1.0))
                    .border_color_if(
                        !is_focused,
                        gpui::rgb(0x50, 0x50, 0x52).opacity(0.3),
                    )
                    .border_color_if(
                        is_focused,
                        gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
                    )
                    .p_x(px(8.0))
                    .flex()
                    .items_center()
                    .accessible(|a| {
                        a.label(format!("Agent selection. Currently selected: {}", self.form.agent))
                            .role(gpui::AccessibilityRole::ComboBox)
                    })
                    .child(
                        Text::new(&self.form.agent)
                            .size(px(12.0))
                            .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
    }

    fn render_model_field(&self) -> impl IntoElement {
        let is_focused = self.form.focused_field == FormField::Model;
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Text::new("Model (Optional)")
                    .size(px(11.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
            )
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border(px(1.0))
                    .border_color_if(
                        !is_focused,
                        gpui::rgb(0x50, 0x50, 0x52).opacity(0.3),
                    )
                    .border_color_if(
                        is_focused,
                        gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
                    )
                    .p_x(px(8.0))
                    .flex()
                    .items_center()
                    .accessible(|a| {
                        a.label("Model selection. Optional.")
                            .role(gpui::AccessibilityRole::ComboBox)
                    })
                    .child(
                        Text::new(self.form.model.as_ref().unwrap_or(&"–".to_string()))
                            .size(px(12.0))
                            .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
    }

    fn render_effort_select(&self) -> impl IntoElement {
        let is_focused = self.form.focused_field == FormField::Effort;
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                Text::new("Effort")
                    .size(px(11.0))
                    .weight(gpui::FontWeight::Semibold)
                    .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
            )
            .child(
                div()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border(px(1.0))
                    .border_color_if(
                        !is_focused,
                        gpui::rgb(0x50, 0x50, 0x52).opacity(0.3),
                    )
                    .border_color_if(
                        is_focused,
                        gpui::rgb(0x4D, 0xD0, 0xE1), // teal focus ring
                    )
                    .p_x(px(8.0))
                    .flex()
                    .items_center()
                    .accessible(|a| {
                        a.label(format!(
                            "Effort level selection. Currently selected: {}",
                            self.form.effort.as_ref().map(|e| e.as_str()).unwrap_or("medium")
                        ))
                        .role(gpui::AccessibilityRole::ComboBox)
                    })
                    .child(
                        Text::new(
                            self.form.effort.as_ref().map(|e| e.as_str()).unwrap_or("medium"),
                        )
                        .size(px(12.0))
                        .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
    }

    fn render_buttons(&self) -> impl IntoElement {
        let cancel_focused = self.form.focused_field == FormField::CancelButton;
        let create_focused = self.form.focused_field == FormField::CreateButton;

        div()
            .flex()
            .gap(px(8.0))
            .margin_t(px(GAP))
            .child(
                div()
                    .flex_1()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0x1E, 0x1E, 0x23))
                    .border_if(cancel_focused, px(1.0))
                    .border_color_if(cancel_focused, gpui::rgb(0x4D, 0xD0, 0xE1)) // teal focus ring
                    .hover(|s| s.bg(gpui::rgb(0x22, 0x22, 0x28)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .accessible(|a| {
                        a.label("Cancel button. Press Escape or click to dismiss without creating.")
                            .role(gpui::AccessibilityRole::Button)
                    })
                    .child(
                        Text::new("Cancel")
                            .size(px(12.0))
                            .weight(gpui::FontWeight::Semibold)
                            .color(gpui::rgb(0xCC, 0xCC, 0xCC)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(FIELD_HEIGHT))
                    .rounded(px(6.0))
                    .bg(gpui::rgb(0xFF, 0x98, 0x00)) // ocean accent
                    .border_if(create_focused, px(1.0))
                    .border_color_if(create_focused, gpui::rgb(0xFF, 0xD0, 0x80)) // lighter teal for contrast
                    .hover(|s| s.bg(gpui::rgb(0xFF, 0xA8, 0x20)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .accessible(|a| {
                        a.label(format!(
                            "Create button. Press Enter to create session with title: {}{}",
                            self.form.title,
                            if self.form.title_error.is_some() { " (validation error)" } else { "" }
                        ))
                        .role(gpui::AccessibilityRole::Button)
                    })
                    .child(
                        Text::new("Create")
                            .size(px(12.0))
                            .weight(gpui::FontWeight::Semibold)
                            .color(gpui::rgb(0xFF, 0xFF, 0xFF)),
                    ),
            )
    }
}
