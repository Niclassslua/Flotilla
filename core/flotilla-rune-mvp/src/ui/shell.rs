use super::*;
use layout::shell::{BAR_HEIGHT, NAVIGATOR_WIDTH, RAIL_WIDTH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ProjectTool {
    Git,
    Issues,
    Files,
    Skills,
    Rules,
}

impl ProjectTool {
    const ALL: [Self; 5] = [
        Self::Git,
        Self::Issues,
        Self::Files,
        Self::Skills,
        Self::Rules,
    ];

    fn control(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Git => ("tool-git", "Git", "git"),
            Self::Issues => ("tool-issues", "Issues", "issues"),
            Self::Files => ("tool-files", "Files", "folder"),
            Self::Skills => ("tool-skills", "Skills", "skills"),
            Self::Rules => ("tool-rules", "Rules", "rules"),
        }
    }
}

fn control(s: &AppState, key: &str, label: &str, glyph: &str) -> El {
    button_content(key, label)
        .help(label)
        .center()
        .size(36.0, 36.0)
        .radius(18.0)
        .fill(rune::Color::TRANSPARENT)
        .child(icon(s, glyph, 18.0))
}

fn capsule() -> El {
    row()
        .center_y()
        .radius(18.0)
        .fill(color(dark::stroke::SUBTLE))
}

pub(super) fn global_bar(s: &AppState) -> El {
    let navigator = control(s, "toggle-navigator", "Navigator", "panel-left")
        .checked(s.navigator_visible)
        .fill(color(dark::surfaces::ELEVATED))
        .on_press(|s: &mut AppState| s.navigator_visible = !s.navigator_visible);
    let logo = row()
        .key("global-bar-logo")
        .label("Flotilla")
        .role("button")
        .help("Home")
        .focusable(true)
        .focus_border(color(dark::accent::OCEAN))
        .w(90.0)
        .h_full()
        .center_y()
        .padding(spacing::X_SMALL)
        .gap(spacing::SMALL)
        .child(icon(s, "sailboat", 22.0).pixels_tint(color(dark::accent::OCEAN)))
        .child(
            row()
                .center_y()
                .child(text("flotilla").font(rune::TextStyle {
                    weight: 800.0,
                    ..theme::BODY
                }))
                .child(
                    text(".")
                        .font(rune::TextStyle {
                            weight: 800.0,
                            ..theme::BODY
                        })
                        .color(color(dark::accent::OCEAN)),
                ),
        )
        .on_press(|s: &mut AppState| s.navigate(Destination::Home));
    let has_back = s.history_entry(false).is_some();
    let back = control(s, "global-back", "Back", "chevron-left")
        .disabled(!has_back)
        .opacity(if has_back { 1.0 } else { 0.4 })
        .on_press(|s: &mut AppState| {
            s.travel(false);
        });
    let has_forward = s.history_entry(true).is_some();
    let forward = control(s, "global-forward", "Forward", "chevron-right")
        .disabled(!has_forward)
        .opacity(if has_forward { 1.0 } else { 0.4 })
        .on_press(|s: &mut AppState| {
            s.travel(true);
        });
    let deferred = |key, label, glyph| control(s, key, label, glyph).disabled(true).opacity(0.5);
    row()
        .key("global-bar")
        .label("Global bar")
        .w_full()
        .h(BAR_HEIGHT)
        .center_y()
        .pl(RAIL_WIDTH)
        .pr(spacing::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .child(
            row()
                .w(if s.navigator_visible {
                    NAVIGATOR_WIDTH
                } else {
                    52.0
                })
                .h_full()
                .padding(spacing::SMALL)
                .center_y()
                .justify_end()
                .fill(color(dark::surfaces::SIDEBAR))
                .child(navigator),
        )
        .child(logo)
        .child(capsule().child(back).child(forward))
        .child(el().grow(1.0))
        .child(
            row()
                .center_y()
                .gap(spacing::SMALL)
                .child(capsule().child(deferred("keep-awake", "Keep Awake", "coffee")))
                .child(
                    capsule()
                        .child(deferred("show-grid", "Grid", "grid"))
                        .child(deferred("show-board", "Board", "board")),
                )
                .child(
                    capsule()
                        .child(
                            control(s, "global-command-palette", "Command Palette", "command")
                                .on_press_tx(AppState::open_palette),
                        )
                        .child(deferred("settings", "Settings", "settings")),
                ),
        )
}

pub(super) fn rail(s: &AppState) -> El {
    let rail_button = |key, label, glyph| {
        control(s, key, label, glyph)
            .size(48.0, 40.0)
            .radius(radii::SMALL)
    };
    let mut rail = col()
        .key("project-tool-rail")
        .label("Project tools")
        .pin(Some(0.0), Some(0.0), None, Some(0.0))
        .w(RAIL_WIDTH)
        .px(spacing::X_SMALL)
        .pt(BAR_HEIGHT + spacing::SMALL)
        .border_sides(
            [0.0, borders::HAIRLINE, 0.0, 0.0],
            color(dark::stroke::SUBTLE),
        )
        .fill(color(dark::surfaces::SIDEBAR))
        .gap(spacing::X_SMALL)
        .child(
            rail_button("tool-home", "Home", "home")
                .checked(s.destination == Destination::Home)
                .fill(active_tool_fill(s.destination == Destination::Home))
                .on_press(|s: &mut AppState| s.navigate(Destination::Home)),
        )
        .child(
            el().w(24.0)
                .h(1.0)
                .ml(12.0)
                .mt(2.0)
                .mb(1.0)
                .fill(color(dark::stroke::SUBTLE)),
        );
    let project = s.active_project();
    for tool in ProjectTool::ALL {
        let (key, label, glyph) = tool.control();
        let mut button = rail_button(key, label, glyph)
            .disabled(project.is_none())
            .opacity(if project.is_some() { 1.0 } else { 0.4 });
        if let Some(project) = project {
            let destination = Destination::ProjectTool(project.id.clone(), tool);
            let active = s.destination == destination;
            button = button
                .checked(active)
                .fill(active_tool_fill(active))
                .on_press(move |s: &mut AppState| s.navigate(destination.clone()));
        }
        rail = rail.child(button);
    }
    rail
}

fn active_tool_fill(active: bool) -> rune::Color {
    if active {
        color(dark::surfaces::ELEVATED)
    } else {
        rune::Color::TRANSPARENT
    }
}

pub(super) fn destination(s: &AppState) -> El {
    let (key, title, description) = match &s.destination {
        Destination::Session(_) => return session::view(s),
        Destination::Home => ("session-view", "Home", "Select a session"),
        Destination::Project(id) => {
            let title = s
                .projects
                .iter()
                .find(|project| project.id == *id)
                .map_or("Project", |project| project.name.as_str());
            (
                "project-overview",
                title,
                "Select a session in the Navigator.",
            )
        }
        Destination::ProjectTool(id, tool) => {
            let project = s
                .projects
                .iter()
                .find(|project| project.id == *id)
                .map_or("Project", |project| project.name.as_str());
            let title = match tool {
                ProjectTool::Git => "Commits",
                tool => tool.control().1,
            };
            return detail_heading("project-tool-view", title)
                .child(caption(project))
                .child(caption("This project tool is planned for a later release."));
        }
    };
    detail_heading(key, title).child(caption(description))
}

fn detail_heading(key: &str, title: &str) -> El {
    col()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .padding(32.0)
        .gap(spacing::SMALL)
        .child(
            text(title)
                .font(rune::TextStyle::new(28.0, 600.0).family(theme::BODY.family))
                .wrap(),
        )
}

pub(super) fn banners(s: &AppState) -> El {
    let mut stack = col().key("banner-stack").w_full();
    if let Some(message) = s.message.as_deref().filter(|_| !s.creating) {
        stack = stack.child(
            caption(message)
                .role("status")
                .wrap()
                .padding(spacing::SMALL)
                .fill(color(dark::surfaces::PANEL)),
        );
    }
    stack
}
