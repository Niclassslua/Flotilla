use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diff {
    pub from: String,
    pub to: String,
    pub files_changed: u32,
    pub insertions: u32,
    pub deletions: u32,
}

impl Diff {
    pub fn new(from: String, to: String, files_changed: u32, insertions: u32, deletions: u32) -> Self {
        Self {
            from,
            to,
            files_changed,
            insertions,
            deletions,
        }
    }

    pub fn total_changes(&self) -> u32 {
        self.insertions + self.deletions
    }

    pub fn summary(&self) -> String {
        format!(
            "{} files, +{} -{}",
            self.files_changed,
            self.insertions,
            self.deletions
        )
    }
}

impl Default for Diff {
    fn default() -> Self {
        Self {
            from: String::new(),
            to: String::new(),
            files_changed: 0,
            insertions: 0,
            deletions: 0,
        }
    }
}
