use rune::{El, text, row, tok};
use crate::models::diff::Diff;

pub struct DiffBadge {
    pub diff: Diff,
}

impl DiffBadge {
    pub fn new(diff: Diff) -> Self {
        Self { diff }
    }

    pub fn render(&self) -> El {
        let t = tok::theme(true);
        let files_text = format!("{} files", self.diff.files_changed);
        let additions_text = format!("+{}", self.diff.insertions);
        let deletions_text = format!("-{}", self.diff.deletions);

        let files_label = text(&files_text).color(t.text_secondary);
        let additions = text(&additions_text).color(tok::accent(1, true)); // Green
        let deletions = text(&deletions_text).color(tok::accent(3, true)); // Red

        row()
            .gap(8.0)
            .padding(6.0)
            .radius(6.0)
            .fill(t.card)
            .child(files_label)
            .child(additions)
            .child(deletions)
    }
}

