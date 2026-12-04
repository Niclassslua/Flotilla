use super::*;
use flotilla_core::{
    present::sidebar::{relative_activity, FleetSmartList},
    session::lifecycle::now_unix_ms,
};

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
    let groups = s.sidebar.groups(&s.projects, &s.sessions, &s.search.text);
    let mut list = col()
        .key("sidebar-list")
        .label("Sessions")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .px(spacing::LARGE)
        .pb(layout::toolbar::HEIGHT + spacing::LARGE)
        .gap(2.0);
    if s.search.text.trim().is_empty() {
        list = list.child(scope_row(
            "all-sessions",
            "All Sessions",
            s.sessions.len(),
            Destination::AllSessions,
            s.destination == Destination::AllSessions,
        ));
        for smart_list in FleetSmartList::ALL {
            let destination = Destination::SmartList(smart_list);
            let count = smart_list.filter(&s.sessions, &s.ci_needs_you).len();
            list = list.child(scope_row(
                format!("smart-list-{}", smart_list.slug()),
                smart_list.title(),
                count,
                destination.clone(),
                s.destination == destination,
            ));
        }
    }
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
    col()
        .key("sidebar")
        .label("Navigator")
        .w(layout::shell::NAVIGATOR_WIDTH)
        .h_full()
        .pt(10.0)
        .gap(5.0)
        .fill(color(dark::surfaces::SIDEBAR))
        .child(row().w_full().px(10.0).child(search))
        .child(list)
        .child(
            button_content("new-session", "New Session")
                .pin(Some(10.0), None, None, Some(10.0))
                .size(layout::toolbar::HEIGHT, layout::toolbar::HEIGHT)
                .center()
                .radius(layout::toolbar::HEIGHT / 2.0)
                .keyboard_focus_only()
                .child(icon(s, "plus", theme::typography::body::SIZE))
                .on_press_tx(AppState::open_create),
        )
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
            || matches!(&s.destination, Destination::ProjectTool(current, _) if current == &id)
    } else {
        s.marks.contains(&destination)
    };
    let (affordance, chevron) = if collapsed {
        ("Expand", theme::icon_map::CHEVRON_RIGHT)
    } else {
        ("Collapse", theme::icon_map::CHEVRON_DOWN)
    };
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
                if !s.fixture {
                    let path = std::path::Path::new(&s.service.tmux.support_dir);
                    if let Err(error) = s.sidebar.save(path) {
                        s.message = Some(format!("Could not save sidebar state: {error}"));
                    }
                }
            }),
        )
        .child(
            row()
                .key(format!("project-{}", project.id))
                .role("button")
                .label(&project.name)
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
                .child(
                    el().size(20.0, 20.0)
                        .center()
                        .radius(5.0)
                        .fill(color(dark::text::INTERACTIVE).alpha(0.2))
                        .child(caption(
                            project
                                .name
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_uppercase()
                                .to_string(),
                        )),
                )
                .child(
                    text(&project.name)
                        .font(theme::LABEL)
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate_middle(),
                )
                .child(caption(count.to_string()))
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.click_destination(destination.clone(), tx)
                }),
        )
}

fn selection_fill(selected: bool) -> rune::Color {
    if selected {
        color(dark::surfaces::ELEVATED)
    } else {
        rune::Color::TRANSPARENT
    }
}

fn scope_row(
    key: impl Into<String>,
    title: &str,
    count: usize,
    destination: Destination,
    selected: bool,
) -> El {
    row()
        .key(key)
        .label(title)
        .role("button")
        .checked(selected)
        .focusable(true)
        .focus_border(color(dark::accent::OCEAN))
        .w_full()
        .h(layout::sidebar::ROW_HEIGHT)
        .px(spacing::SMALL)
        .center_y()
        .gap(spacing::SMALL)
        .radius(radii::SMALL)
        .fill(selection_fill(selected))
        .hover_fill(color(dark::surfaces::ELEVATED))
        .child(
            text(title)
                .font(theme::LABEL)
                .min_w(0.0)
                .grow(1.0)
                .truncate(),
        )
        .child(caption(count.to_string()))
        .on_press(move |s: &mut AppState| s.navigate(destination.clone()))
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
                    weight: 650.0,
                    ..theme::LABEL
                })
                .w_full()
                .truncate(),
        )
        .child(
            row()
                .center_y()
                .gap(spacing::SMALL)
                .child(badge(session, true))
                .child(diff_badge(s.diff_stats.get(id))),
        )
        .on_press_tx(move |s: &mut AppState, tx| s.click_destination(destination.clone(), tx))
}
