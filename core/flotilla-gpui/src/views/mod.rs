use gpui::*;

pub fn sidebar_view(cx: &mut ViewContext<Self>) -> impl IntoElement {
    div()
        .w(px(280.0))
        .bg(rgb(0x121216))
        .p(px(8.0))
        .child(text("Fleet Sidebar").text_color(rgb(0xffffff)))
}

pub fn session_view(cx: &mut ViewContext<Self>) -> impl IntoElement {
    div()
        .flex_1()
        .bg(rgb(0x0a0a0c))
        .p(px(16.0))
        .child(text("Session View").text_color(rgb(0xffffff)))
}

pub fn status_badge(status: &str) -> impl IntoElement {
    div()
        .px(px(8.0))
        .py(px(4.0))
        .bg(rgb(0x1ec98e))
        .rounded(px(4.0))
        .child(text(status).text_color(rgb(0xffffff)))
}

pub fn diff_badge(added: u32, removed: u32) -> impl IntoElement {
    div()
        .flex()
        .gap(px(8.0))
        .child(
            div()
                .child(text(format!("+{}", added)).text_color(rgb(0x22c55e)))
        )
        .child(
            div()
                .child(text(format!("−{}", removed)).text_color(rgb(0xff5555)))
        )
}
