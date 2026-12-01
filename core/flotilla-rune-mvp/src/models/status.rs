use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CICheckState {
    Pending,
    Passing,
    Failing,
    Skipped,
}

impl CICheckState {
    pub fn label(&self) -> &'static str {
        match self {
            CICheckState::Pending => "Running",
            CICheckState::Passing => "Passed",
            CICheckState::Failing => "Failed",
            CICheckState::Skipped => "Skipped",
        }
    }

    pub fn color(&self) -> (f32, f32, f32) {
        // RGB tuples for status colors (normalized to 0–1)
        match self {
            CICheckState::Pending => (0.95, 0.60, 0.0), // Orange
            CICheckState::Passing => (0.19, 0.84, 0.59), // Green
            CICheckState::Failing => (0.90, 0.26, 0.26), // Red
            CICheckState::Skipped => (0.60, 0.60, 0.60), // Gray
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Running,
    Ci(CICheckState),
    Error(String),
    Idle,
}

impl Status {
    pub fn label(&self) -> String {
        match self {
            Status::Running => "Running".to_string(),
            Status::Ci(state) => state.label().to_string(),
            Status::Error(_) => "Error".to_string(),
            Status::Idle => "Idle".to_string(),
        }
    }

    pub fn color(&self) -> (f32, f32, f32) {
        match self {
            Status::Running => (0.95, 0.60, 0.0),
            Status::Ci(state) => state.color(),
            Status::Error(_) => (0.90, 0.26, 0.26),
            Status::Idle => (0.70, 0.70, 0.70),
        }
    }

    pub fn is_actionable(&self) -> bool {
        matches!(self, Status::Error(_))
    }
}

