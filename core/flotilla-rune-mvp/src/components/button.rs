use rune::{El, text, tok};

pub struct Button {
    pub label: String,
}

impl Button {
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_string(),
        }
    }

    pub fn render(&self) -> El {
        let t = tok::theme(true);
        let label = text(&self.label)
            .color(t.text);

        rune::el()
            .key(&self.label)
            .role("button")
            .focusable(true)
            .padding(12.0)
            .radius(6.0)
            .fill(tok::accent(0, true))
            .child(label)
    }
}


