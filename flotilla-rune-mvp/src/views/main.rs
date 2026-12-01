use rune::{Cx, El, col, text, tok};
use crate::models::{Session, Status, CICheckState};
use crate::views::SessionListView;


pub struct MainView {
    pub sessions: Vec<Session>,
}

impl MainView {
    pub fn new() -> Self {
        Self {
            sessions: vec![],
        }
    }

    pub fn with_mock_data() -> Self {
        let session1 = Session::new(
            "sess-1".to_string(),
            "Session 1: Feature X".to_string(),
            "feature/x".to_string(),
        )
        .with_status(Status::Ci(crate::models::CICheckState::Passing))
        .with_description("Working on feature X implementation".to_string());

        let session2 = Session::new(
            "sess-2".to_string(),
            "Session 2: Bug Fix".to_string(),
            "fix/bug-y".to_string(),
        )
        .with_status(Status::Ci(crate::models::CICheckState::Pending));

        let session3 = Session::new(
            "sess-3".to_string(),
            "Session 3: Refactor".to_string(),
            "refactor/module-z".to_string(),
        )
        .with_status(Status::Ci(crate::models::CICheckState::Failing));

        Self {
            sessions: vec![session1, session2, session3],
        }
    }

    pub fn render(&self) -> El {
        let t = tok::theme(true);
        let list_view = SessionListView::new(self.sessions.clone());
        let list_el = list_view.render();

        col()
            .w_full()
            .h_full()
            .fill(t.bg)
            .child(
                col()
                    .gap(16.0)
                    .padding(16.0)
                    .w_full()
                    .child(text("Flotilla Sessions").color(t.text))
                    .child(list_el)
            )
    }
}

impl Default for MainView {
    fn default() -> Self {
        Self::new()
    }
}

