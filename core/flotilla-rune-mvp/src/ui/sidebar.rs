use super::*;
use flotilla_core::{present::sidebar::relative_activity, session::lifecycle::now_unix_ms};

pub(super) fn view(s: &AppState) -> El {
    let mut search = row()
        .key("search-bar")
        .w_full()
        .h(28.0)
        .center_y()
        .gap(spacing::X_SMALL)
        .px(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .radius(radii::MEDIUM)
        .child(icon(s, "search", 14.0))
        .child(
            text_input(&s.search, theme::LABEL)
                .key("search")
                .label("Search sessions…")
                .placeholder("Search sessions…", color(dark::text::SECONDARY))
                .single_line()
                .min_w(0.0)
                .grow(1.0)
                .on_edit(|s: &mut AppState| &mut s.search)
                .on_input_key(|s: &mut AppState, event, _| {
                    if matches!(event.key, rune::Key::Escape) {
                        s.search.clear();
                        true
                    } else {
                        false
                    }
                }),
        );
    if !s.search.text.is_empty() {
        search = search.child(
            button_content("clear-search", "Clear search")
                .center()
                .size(20.0, 20.0)
                .child(icon(s, theme::icon_map::XMARK, 11.0))
                .on_press_tx(|s: &mut AppState, tx| {
                    s.search.clear();
                    tx.focus("search", true);
                }),
        );
    }
    if s.projects.len() > 1 {
        search = search.child(
            button_content("project-disclosure-menu", "Project disclosure")
                .center()
                .size(20.0, 20.0)
                .fill(rune::Color::TRANSPARENT)
                .help("Expand or collapse projects")
                .on_press(|s: &mut AppState| {
                    s.sidebar_disclosure_menu = !s.sidebar_disclosure_menu;
                })
                .child(icon(s, "chevron-down", 11.0)),
        );
    }
    let groups = s.sidebar.groups(&s.projects, &s.sessions, &s.search.text);
    let mut list = col()
        .key("sidebar-list")
        .label("Sessions")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .px(spacing::LARGE)
        .pb(spacing::SMALL)
        .gap(2.0);
    if groups.is_empty() {
        let label = if s.search.text.trim().is_empty() {
            "No sessions yet"
        } else {
            "No matches"
        };
        list = list.child(caption(label).padding(spacing::X_SMALL));
    }
    for mut group in groups {
        if s.fixture {
            // The Mac reference renders UUID order for its in-memory fixture fleet.
            group.sessions.sort_by_key(|session| &session.id);
        }
        if let Some(project) = group.project {
            list = list.child(project_row(
                s,
                project,
                group.sessions.len(),
                group.collapsed,
            ));
        } else {
            list = list.child(caption("General Sessions").padding(spacing::X_SMALL));
        }
        if !group.collapsed {
            for session in group.sessions {
                list = list.child(session_row(s, session));
            }
        }
    }
    let toolbar = row().w_full().px(10.0).center_y().child(search.grow(1.0));
    let footer = row()
        .key("navigator-footer")
        .w_full()
        .padding(spacing::SMALL)
        .child({
            let can_create = s.ready && !s.fixture && !s.busy;
            button_content("new-session", "New Session")
                .size(layout::toolbar::HEIGHT, layout::toolbar::HEIGHT)
                .center()
                .radius(layout::toolbar::HEIGHT / 2.0)
                .fill(color(if can_create {
                    dark::text::PRIMARY
                } else {
                    dark::stroke::MEDIUM
                }))
                .border(borders::THIN, color(dark::stroke::MEDIUM))
                .help("New Session")
                .child(icon(s, "plus", 17.0).pixels_tint(color(if can_create {
                    dark::surfaces::CANVAS
                } else {
                    dark::text::PRIMARY
                })))
                .on_press_tx(AppState::open_create)
        });
    let mut sidebar = col()
        .key("sidebar")
        .label("Navigator")
        .w(s.navigator_width)
        .h_full()
        .pt(10.0)
        .gap(5.0)
        .fill(color(dark::surfaces::SIDEBAR))
        .child(toolbar);
    if s.sidebar_disclosure_menu && s.projects.len() > 1 {
        let mut menu = col()
            .key("project-disclosure-menu-list")
            .w_full()
            .px(10.0)
            .gap(2.0);
        for (collapsed, key, label) in [
            (false, "expand-all-projects", "Expand All"),
            (true, "collapse-all-projects", "Collapse All"),
        ] {
            menu = menu.child(
                button_content(key, label)
                    .w_full()
                    .px(spacing::SMALL)
                    .py(spacing::X_SMALL)
                    .radius(radii::SMALL)
                    .fill(color(dark::surfaces::ELEVATED))
                    .hover_fill(color(dark::surfaces::PANEL))
                    .on_press(move |s: &mut AppState| {
                        s.sidebar.set_projects_collapsed(&s.projects, collapsed);
                        s.sidebar_disclosure_menu = false;
                        save(s);
                    })
                    .child(caption(label).color(color(dark::text::PRIMARY))),
            );
        }
        sidebar = sidebar.child(menu);
    }
    let divider = el()
        .key("navigator-divider")
        .w(5.0)
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .cursor(rune::Cursor::ResizeEw)
        .on_drag(|s: &mut AppState, drag, _| match drag.phase {
            rune::Phase::Down => drag.data = s.navigator_width,
            rune::Phase::Move => s.navigator_width = (drag.data + drag.dx).clamp(MIN_WIDTH, MAX_WIDTH),
            rune::Phase::Up if drag.cancelled() => s.navigator_width = drag.data,
            rune::Phase::Up => save_width(s),
        });
    sidebar.child(list).child(footer).child(divider)
}

// Same range as the Mac `FlotillaLayoutWidth.sidebarMin`/`sidebarMax`.
const MIN_WIDTH: f32 = 260.0;
const MAX_WIDTH: f32 = 560.0;
const WIDTH_FILE: &str = "navigator-width.json";

pub(crate) fn load_width(directory: &std::path::Path) -> Option<f32> {
    let bytes = std::fs::read(directory.join(WIDTH_FILE)).ok()?;
    let width: f32 = serde_json::from_slice(&bytes).ok()?;
    Some(width.clamp(MIN_WIDTH, MAX_WIDTH))
}

fn save_width(s: &AppState) {
    if s.fixture {
        return;
    }
    let path = std::path::Path::new(&s.service.tmux.support_dir).join(WIDTH_FILE);
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, s.navigator_width.to_string()).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
}

fn save(s: &mut AppState) {
    if !s.fixture {
        let path = std::path::Path::new(&s.service.tmux.support_dir);
        if let Err(error) = s.sidebar.save(path) {
            s.message = Some(format!("Could not save sidebar state: {error}"));
        }
    }
}

fn project_row(
    s: &AppState,
    project: &flotilla_core::store::CoreProjectRecord,
    count: usize,
    collapsed: bool,
) -> El {
    let id = project.id.clone();
    let destination = Destination::Project(id.clone());
    let selected = if s.marks.is_empty() {
        s.destination == destination
            || matches!(&s.destination, Destination::ProjectTool(current, _) | Destination::ProjectGitContext(current, _) if current == &id)
    } else {
        s.marks.contains(&destination)
    };
    let (affordance, chevron) = if collapsed {
        ("Expand", theme::icon_map::CHEVRON_RIGHT)
    } else {
        ("Collapse", theme::icon_map::CHEVRON_DOWN)
    };
    let path_label = std::env::var_os("HOME")
        .and_then(|home| {
            std::path::Path::new(&project.root_path)
                .strip_prefix(home)
                .ok()
        })
        .map_or_else(
            || project.root_path.clone(),
            |relative| format!("~/{}", relative.display()),
        );
    row()
        .w_full()
        .h(layout::shell::NAVIGATOR_PROJECT_HEIGHT)
        .center_y()
        .px(spacing::SMALL)
        .radius(radii::SMALL)
        .fill(selection_fill(selected))
        .child(
            button_content(
                format!("project-disclosure-{id}"),
                &format!("{affordance} {}", project.name),
            )
            .center()
            .size(18.0, 26.0)
            .fill(rune::Color::TRANSPARENT)
            .child(icon(s, chevron, 12.0))
            .on_press(move |s: &mut AppState| {
                s.sidebar.toggle_project(&id);
                save(s);
            }),
        )
        .child(
            row()
                .key(format!("project-{}", project.id))
                .role("button")
                .label(&project.name)
                .help(&path_label)
                .checked(selected)
                .focusable(true)
                .focus_border(color(dark::accent::OCEAN))
                .h_full()
                .grow(1.0)
                .min_w(0.0)
                .center_y()
                .gap(spacing::SMALL)
                .px(spacing::X_SMALL)
                .hover_fill(color(dark::surfaces::ELEVATED))
                .child(home::project_mark(s, project, 26.0))
                .child(
                    text(&project.name)
                        .font(rune::TextStyle {
                            weight: 600.0,
                            ..theme::LABEL
                        })
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate(),
                )
                .child(caption(count.to_string()))
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.click_destination(destination.clone(), tx)
                }),
        )
}

fn selection_fill(selected: bool) -> rune::Color {
    if selected {
        color(dark::text::PRIMARY).alpha(0.08)
    } else {
        rune::Color::TRANSPARENT
    }
}

fn session_row(s: &AppState, session: &CoreSessionRecord) -> El {
    let id = &session.id;
    let destination = Destination::Session(id.clone());
    let selected = if s.marks.is_empty() {
        s.selected.as_ref() == Some(id)
    } else {
        s.marks.contains(&destination)
    };
    let agent = session.agent.display_name();
    let context = session.worktree.as_ref().map_or_else(
        || agent.to_owned(),
        |worktree| format!("{agent} · {}", worktree.branch_name),
    );
    let grid_active =
        s.destination.is_collection() && s.presentation == super::shell::Presentation::Grid;
    let grid_member = grid_active && grid::is_member(s, id);
    let grid_id = id.clone();
    let open_id = id.clone();
    let menu_id = id.clone();
    let footer = row()
        .center_y()
        .gap(spacing::SMALL)
        .w_full()
        .child(badge(session, true))
        .children(super::inspector_checks::badge(s, id))
        .children(super::share::badge(session))
        .child(diff_badge(s.diff_stats.get(id)))
        .child(el().grow(1.0));
    col()
        .key(format!("session-row-{id}"))
        .label(&session.title)
        .role("button")
        .checked(selected)
        .focusable(true)
        .focus_border(color(dark::accent::OCEAN))
        .w_full()
        .h(layout::shell::NAVIGATOR_ROW_HEIGHT)
        .px(spacing::MEDIUM)
        .justify_center()
        .gap(2.0)
        .radius(radii::SMALL)
        .border(
            if grid_member { borders::MEDIUM } else { 0.0 },
            color(dark::accent::OCEAN),
        )
        .fill(selection_fill(selected))
        .hover_fill(color(dark::surfaces::ELEVATED))
        .child(
            row()
                .center_y()
                .gap(spacing::X_SMALL)
                .w_full()
                .child(logo(s, session.agent, 13.0))
                .child(caption(context).min_w(0.0).grow(1.0).truncate())
                .child(caption(relative_activity(
                    session.last_active_at_unix_ms,
                    now_unix_ms(),
                ))),
        )
        .child(
            text(&session.title)
                .font(rune::TextStyle {
                    weight: 600.0,
                    ..theme::LABEL
                })
                .w_full()
                .truncate(),
        )
        .child(footer)
        .on_press_tx(move |s: &mut AppState, tx| {
            if s.destination.is_collection() && s.presentation == super::shell::Presentation::Grid {
                grid::toggle_membership(s, &grid_id);
            } else {
                s.click_destination(destination.clone(), tx);
            }
        })
        .on_double_press_tx(move |s: &mut AppState, _| {
            if s.destination.is_collection() && s.presentation == super::shell::Presentation::Grid {
                s.presentation = super::shell::Presentation::Focus;
                s.select(open_id.clone());
            }
        })
        .on_secondary_press(move |s: &mut AppState, _, tx| {
            s.remember_overlay_focus(tx);
            s.session_actions = Some(menu_id.clone());
            tx.focus("session-actions-close", true);
        })
}
