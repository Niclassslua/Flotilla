/// Session view: Terminal + header bar with session metadata and controls.
///
/// Minimal MVP: placeholder for now pending GPUI API stabilization.
/// Full implementation deferred until core GPUI patterns are verified.

use gpui::prelude::*;
use uuid::Uuid;
use serde::{Deserialize, Serialize};

/// Session metadata for header display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMetadata {
    pub id: Uuid,
    pub title: String,
}

/// Session view: combines header and terminal.
pub struct SessionView {
    metadata: SessionMetadata,
}

impl SessionView {
    pub fn new(metadata: SessionMetadata) -> Self {
        Self { metadata }
    }
}

