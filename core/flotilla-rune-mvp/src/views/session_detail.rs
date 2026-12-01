use rune::{El, col, row, text, tok};
use crate::models::Session;
use crate::components::{StatusBadge, DiffBadge};
use crate::models::Diff;

pub struct SessionDetailView {
    pub session: Session,
    pub diff: Option<Diff>,
}

impl SessionDetailView {
    pub fn new(session: Session) -> Self {
        Self {
            session,
            diff: None,
        }
    }

    pub fn with_diff(mut self, diff: Diff) -> Self {
        self.diff = Some(diff);
        self
    }

    pub fn render(&self) -> El {
        let t = tok::theme(true);
        let badge = StatusBadge::new(self.session.status.clone());
        let status_el = badge.render();

        let name_text = text(&self.session.name)
            .color(t.text);

        let branch_text = text(&format!("Branch: {}", self.session.branch))
            .color(t.text_secondary);

        let created_text = text(&format!("Created: {}", self.session.created_at))
            .color(t.text_secondary);

        let mut detail_col = col()
            .gap(16.0)
            .padding(24.0)
            .w_full()
            .child(row()
                .gap(12.0)
                .child(col()
                    .gap(8.0)
                    .child(name_text)
                    .child(branch_text)
                    .child(created_text))
                .child(status_el));

        if let Some(ref diff) = self.diff {
            let diff_badge = DiffBadge::new(diff.clone());
            let diff_el = diff_badge.render();

            detail_col = detail_col.child(
                col()
                    .gap(8.0)
                    .child(text("Changes").color(t.text_secondary))
                    .child(diff_el)
            );
        }

        if let Some(ref desc) = self.session.description {
            detail_col = detail_col.child(
                col()
                    .gap(8.0)
                    .child(text("Description").color(t.text_secondary))
                    .child(text(desc).color(t.text_secondary))
            );
        }

        col()
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(detail_col)
    }
}

