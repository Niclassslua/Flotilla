use rune::{El, text, row, tok};
use crate::models::status::Status;

pub struct StatusBadge {
    pub status: Status,
}

impl StatusBadge {
    pub fn new(status: Status) -> Self {
        Self { status }
    }

    pub fn render(&self) -> El {
        let t = tok::theme(true);
        let dot_size = 8.0;
        let label = self.status.label();

        let dot = rune::el()
            .key("status_dot")
            .size(dot_size, dot_size)
            .radius(dot_size / 2.0)
            .fill(match self.status {
                Status::Running => tok::accent(2, true),
                Status::Ci(ref state) => match state {
                    crate::models::CICheckState::Passing => tok::accent(1, true),
                    crate::models::CICheckState::Failing => tok::accent(3, true),
                    crate::models::CICheckState::Pending => tok::accent(2, true),
                    crate::models::CICheckState::Skipped => t.text_secondary,
                },
                Status::Error(_) => tok::accent(3, true),
                Status::Idle => t.text_secondary,
            });

        let text_view = text(&label).color(t.text);

        row()
            .gap(4.0)
            .padding(6.0)
            .radius(11.0)
            .fill(t.card)
            .child(dot)
            .child(text_view)
    }
}


