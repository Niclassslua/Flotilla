use serde::{Deserialize, Serialize};
use crate::models::status::Status;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub branch: String,
    pub created_at: String,
    pub description: Option<String>,
}

impl Session {
    pub fn new(id: String, name: String, branch: String) -> Self {
        Self {
            id,
            name,
            status: Status::Idle,
            branch,
            created_at: "2026-12-01T00:00:00Z".to_string(),
            description: None,
        }
    }

    pub fn with_status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }

    pub fn with_description(mut self, desc: String) -> Self {
        self.description = Some(desc);
        self
    }
}

impl PartialEq for Session {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Session {}
