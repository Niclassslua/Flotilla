use super::*;
use flotilla_core::present::sidebar::{session_group_chips, FleetGroup};
use flotilla_core::project::knowledge::Kind;
use layout::shell::{BAR_HEIGHT, GROUP_BAR_HEIGHT, RAIL_WIDTH};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Presentation {
    #[default]
    Focus,
    Grid,
    Board,
}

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
        .fill(color(dark::surfaces::PANEL))
        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
}

pub(super) fn global_bar(s: &AppState) -> El {
    let navigator = control(s, "toggle-navigator", "Navigator", "panel-left")
        .checked(s.navigator_visible)
        .fill(color(dark::surfaces::ELEVATED))
        .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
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
        .child(icon(s, "sailboat", 18.0).pixels_tint(color(dark::accent::OCEAN)))
        .child(
            row()
                .center_y()
                .child(text("flotilla").font(rune::TextStyle {
                    size: 17.0,
                    weight: 800.0,
                    tracking: -1.0,
                    ..theme::BODY
                }))
                .child(
                    text(".")
                        .font(rune::TextStyle {
                            size: 17.0,
                            weight: 800.0,
                            tracking: -1.0,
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
    row()
        .key("global-bar")
        .label("Global bar")
        .w_full()
        .h(BAR_HEIGHT)
        .center_y()
        .pl(RAIL_WIDTH)
        .pr(spacing::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
        .child(
            row()
                .w(if s.navigator_visible {
                    s.navigator_width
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
                .child(capsule().child({
                    let on = s.keep_awake.is_on();
                    button_content("keep-awake", "Keep Awake")
                        .help(if on {
                            "Keeping the computer awake — click to allow sleep"
                        } else {
                            "Keep the computer awake"
                        })
                        .center()
                        .size(36.0, 36.0)
                        .radius(18.0)
                        .fill(if on {
                            color(dark::accent::OCEAN).alpha(0.18)
                        } else {
                            rune::Color::TRANSPARENT
                        })
                        .checked(on)
                        .child(icon(s, "coffee", 18.0).pixels_tint(color(if on {
                            dark::accent::OCEAN
                        } else {
                            dark::text::PRIMARY
                        })))
                        .on_press(|s: &mut AppState| {
                            if let Err(error) = s.keep_awake.toggle() {
                                s.message = Some(error);
                            }
                        })
                }))
                .child(
                    capsule()
                        .child({
                            let active = s.destination.is_collection()
                                && s.presentation == Presentation::Grid;
                            button_content("show-grid", "Grid")
                                .help("Grid")
                                .center()
                                .size(36.0, 36.0)
                                .radius(18.0)
                                .fill(if active {
                                    color(dark::accent::OCEAN).alpha(0.18)
                                } else {
                                    rune::Color::TRANSPARENT
                                })
                                .checked(active)
                                .child(icon(s, "grid", 18.0).pixels_tint(color(if active {
                                    dark::accent::OCEAN
                                } else {
                                    dark::text::PRIMARY
                                })))
                                .on_press(|s: &mut AppState| {
                                    s.toggle_presentation(Presentation::Grid);
                                })
                        })
                        .child({
                            let active = s.destination.is_collection()
                                && s.presentation == Presentation::Board;
                            button_content("show-board", "Board")
                                .help("Board")
                                .center()
                                .size(36.0, 36.0)
                                .radius(18.0)
                                .fill(if active {
                                    color(dark::accent::OCEAN).alpha(0.18)
                                } else {
                                    rune::Color::TRANSPARENT
                                })
                                .checked(active)
                                .child(icon(s, "board", 18.0).pixels_tint(color(if active {
                                    dark::accent::OCEAN
                                } else {
                                    dark::text::PRIMARY
                                })))
                                .on_press(|s: &mut AppState| {
                                    s.toggle_presentation(Presentation::Board);
                                })
                        }),
                )
                .child(
                    capsule()
                        .child(
                            control(s, "global-command-palette", "Command Palette", "command")
                                .on_press_tx(AppState::open_palette),
                        )
                        .child(
                            control(s, "settings", "Settings", "settings")
                                .on_press_tx(AppState::open_settings),
                        ),
                ),
        )
}

pub(super) fn rail(s: &AppState) -> El {
    let rail_button = |key, label, glyph, active: bool| {
        let tint = color(if active {
            dark::accent::OCEAN
        } else {
            dark::text::SECONDARY
        });
        let mut btn = if s.settings.values.workspace.sidebar_rail_labels {
            col()
                .key(key)
                .label(label)
                .role("button")
                .help(label)
                .size(48.0, 40.0)
                .center()
                .focusable(true)
                .radius(radii::SMALL)
                .focus_border(color(dark::accent::OCEAN))
                .child(icon(s, glyph, 15.0).pixels_tint(tint))
                .child(caption(label).color(tint).max_w(46.0).truncate())
        } else {
            button_content(key, label)
                .help(label)
                .center()
                .size(48.0, 40.0)
                .radius(radii::SMALL)
                .fill(rune::Color::TRANSPARENT)
                .child(icon(s, glyph, 18.0).pixels_tint(tint))
        };
        if active {
            btn = btn.child(
                el().size(3.0, 20.0)
                    .absolute(0.0, 10.0)
                    .radius(1.5)
                    .fill(color(dark::accent::OCEAN)),
            );
        }
        btn
    };
    let home_active = s.destination == Destination::Home;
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
            rail_button("tool-home", "Home", "home", home_active)
                .checked(home_active)
                .fill(active_tool_fill(home_active))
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
        let destination = project.map(|p| Destination::ProjectTool(p.id.clone(), tool));
        let active = project.is_some_and(|p| {
            destination.as_ref() == Some(&s.destination)
                || matches!(&s.destination, Destination::ProjectGitContext(id, _)
                    if tool == ProjectTool::Git && id == &p.id)
        });
        let mut button = rail_button(key, label, glyph, active)
            .disabled(project.is_none())
            .opacity(if project.is_some() { 1.0 } else { 0.4 });
        if let Some(destination) = destination {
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
        color(dark::accent::OCEAN).alpha(0.12)
    } else {
        rune::Color::TRANSPARENT
    }
}

pub(super) fn destination(s: &AppState, reduced_motion: bool) -> El {
    match &s.destination {
        Destination::Session(_) => session::view(s),
        Destination::AllSessions | Destination::SmartList(_) => {
            let title = match &s.destination {
                Destination::SmartList(list) => list.title(),
                _ => "Sessions",
            };
            match s.presentation {
                Presentation::Focus => {
                    if s.selected.is_some() {
                        session::view(s)
                    } else {
                        detail_heading("session-view", title)
                            .child(caption(s.session_scope().empty_description()))
                    }
                }
                Presentation::Grid => col()
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .child(session_group_bar(s))
                    .child(grid::view(s)),
                Presentation::Board => col()
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .child(session_group_bar(s))
                    .child(board::view(s)),
            }
        }
        Destination::Home => home::view(s, reduced_motion),
        Destination::Project(id) => project_overview::view(s, id),
        Destination::ProjectGitContext(id, _) => project_tool(s, id, ProjectTool::Git),
        Destination::ProjectTool(id, tool) => project_tool(s, id, *tool),
    }
}

fn project_tool(s: &AppState, id: &str, tool: ProjectTool) -> El {
    let Some(project) = s.projects.iter().find(|project| project.id == *id) else {
        return detail_heading("project-tool-view", "Project unavailable");
    };
    let content = match tool {
        ProjectTool::Files => project_files::view(s, &project.root_path),
        ProjectTool::Issues => project_issues::view(s, id),
        ProjectTool::Skills => project_knowledge::view(s, &project.root_path, &project.name, Kind::Skills),
        ProjectTool::Rules => project_knowledge::view(s, &project.root_path, &project.name, Kind::Rules),
        ProjectTool::Git => project_git::view(s, project),
    };
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(return_bar(s, project, tool))
        .child(row().grow(1.0).min_h(0.0).w_full().child(content))
}

/// `< Overview / Project / Tool` breadcrumb above every project tool, like
/// the Mac `SurfaceReturnBar`.
fn return_bar(
    s: &AppState,
    project: &flotilla_core::store::CoreProjectRecord,
    tool: ProjectTool,
) -> El {
    let id = project.id.clone();
    let tool_title = tool.control().1;
    let slash = || caption("/").color(color(dark::text::MUTED));
    let medium = rune::TextStyle::new(theme::CAPTION.size, 500.0).family(theme::BODY.family);
    row()
        .key("project-return-bar")
        .label(&format!("{}, {tool_title}", project.name))
        .w_full()
        .px(spacing::LARGE)
        .py(spacing::SMALL)
        .center_y()
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::HAIRLINE, 0.0], color(dark::stroke::SUBTLE))
        .child(
            row()
                .key("project-return-to-overview")
                .label("Overview")
                .role("button")
                .focusable(true)
                .center_y()
                .gap(3.0)
                .radius(radii::SMALL)
                .hover_fill(color(dark::stroke::SUBTLE))
                .focus_border(color(dark::accent::OCEAN))
                .child(icon(s, "chevron-left", 10.0))
                .child(caption("Overview").font(medium))
                .on_press(move |s: &mut AppState| s.navigate(Destination::Project(id.clone()))),
        )
        .child(slash())
        .child(caption(&project.name).font(medium))
        .child(slash())
        .child(
            caption(tool_title)
                .font(rune::TextStyle::new(theme::CAPTION.size, 600.0).family(theme::BODY.family))
                .color(color(dark::text::PRIMARY)),
        )
}

pub(super) fn session_group_bar(s: &AppState) -> El {
    let chips = session_group_chips(&s.projects, &s.sessions);
    let mut chip_row = row().center_y().gap(spacing::X_SMALL).grow(1.0).min_w(0.0);
    for chip in chips {
        let is_active = s.session_group == chip.group;
        let group = chip.group.clone();
        let mut button = row()
            .key(format!("sessions-group-{}", chip.key_slug))
            .label(&chip.title)
            .role("button")
            .checked(is_active)
            .focusable(true)
            .focus_border(color(dark::accent::OCEAN))
            .center_y()
            .gap(6.0)
            .px(spacing::MEDIUM)
            .py(5.0)
            .radius(999.0)
            .fill(if is_active {
                color(dark::accent::OCEAN).alpha(0.16)
            } else {
                rune::Color::TRANSPARENT
            })
            .border(
                borders::THIN,
                if is_active {
                    color(dark::accent::OCEAN).alpha(0.5)
                } else {
                    rune::Color::TRANSPARENT
                },
            )
            .hover_fill(color(dark::surfaces::ELEVATED));
        if chip.group != FleetGroup::All {
            let badge_char = if chip.group == FleetGroup::General {
                "G".to_owned()
            } else {
                chip.title
                    .chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string()
            };
            button = button.child(
                el().size(15.0, 15.0)
                    .center()
                    .radius(4.0)
                    .fill(color(dark::text::INTERACTIVE).alpha(0.2))
                    .child(caption(badge_char)),
            );
        }
        button = button
            .child(
                text(&chip.title)
                    .font(rune::TextStyle {
                        weight: if is_active { 600.0 } else { 400.0 },
                        ..theme::LABEL
                    })
                    .color(if is_active {
                        color(dark::text::PRIMARY)
                    } else {
                        color(dark::text::SECONDARY)
                    }),
            )
            .child(
                caption(chip.count.to_string())
                    .font(theme::MONO_CAPTION)
                    .color(color(dark::text::MUTED)),
            )
            .on_press(move |s: &mut AppState| s.set_session_group(group.clone()));
        chip_row = chip_row.child(button);
    }

    let mut bar = row()
        .key("sessions-group-bar")
        .label("Session groups")
        .w_full()
        .h(GROUP_BAR_HEIGHT)
        .px(spacing::MEDIUM)
        .center_y()
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::PANEL))
        .border_sides(
            [0.0, 0.0, borders::HAIRLINE, 0.0],
            color(dark::stroke::SUBTLE),
        )
        .child(chip_row);
    if s.presentation == Presentation::Grid {
        bar = bar.child(grid::controls(s));
    }
    bar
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
    let mut stack = col().key("banner-stack").w_full().children(super::tools::banner(s)).children(super::share::banner(s));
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
