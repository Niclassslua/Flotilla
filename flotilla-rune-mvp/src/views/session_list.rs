use rune::{El, col, row, text, tok};
use crate::models::Session;
use crate::components::StatusBadge;

pub struct SessionListView {
    pub sessions: Vec<Session>,
}

impl SessionListView {
    pub fn new(sessions: Vec<Session>) -> Self {
        Self { sessions }
    }

    pub fn render(&self) -> El {
        let t = tok::theme(true);
        let mut list = col()
            .gap(8.0)
            .padding(16.0)
            .w_full();

        for session in &self.sessions {
            let badge = StatusBadge::new(session.status.clone());
            let status_el = badge.render();

            let name_text = text(&session.name)
                .color(t.text);

            let branch_text = text(&session.branch)
                .color(t.text_secondary);

            let session_row = row()
                .gap(12.0)
                .padding(12.0)
                .radius(8.0)
                .fill(t.card)
                .w_full()
                .child(col()
                    .gap(4.0)
                    .child(name_text)
                    .child(branch_text))
                .child(status_el);

            list = list.child(session_row);
        }

        col()
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(list)
    }
}


