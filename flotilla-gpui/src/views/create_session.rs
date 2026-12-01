/// Create session modal: Form for launching new sessions.
///
/// Minimal MVP: placeholder structure only.
/// Full rendering deferred pending GPUI API stabilization.

use uuid::Uuid;
use serde::{Deserialize, Serialize};

/// Session creation form state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionForm {
    pub title: String,
    pub goal: String,
    pub project_id: Option<Uuid>,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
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
        }
    }
}

impl CreateSessionForm {
    pub fn validate(&mut self) -> bool {
        !self.title.trim().is_empty()
    }
}

/// Available projects for selection.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectOption {
    pub id: Uuid,
    pub name: String,
}

/// Create session view.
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

    pub fn close(&mut self) {
        self.is_open = false;
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }
}

