use super::*;
use flotilla_core::{present::sidebar::relative_activity, session::lifecycle::now_unix_ms};

pub(super) fn view(s: &AppState) -> El {
    let mut search = row()
        .key("search-bar")
        .w_full()
        .center_y()
        .gap(spacing::X_SMALL)
        .padding(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .radius(radii::MEDIUM)
        .child(icon(s, "search", theme::typography::caption::SIZE))
        .child(
            text_input(&s.search, theme::CAPTION)
                .key("search")
                .label("Search sessions…")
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
                .child(icon(
                    s,
                    theme::icon_map::XMARK,
                    theme::typography::caption::SIZE,
                ))
                .on_press(|s: &mut AppState| s.search.clear()),
        );
    }
    let groups = s.sidebar.groups(&s.projects, &s.sessions, &s.search.text);
    let mut list = col()
        .key("sidebar-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .gap(spacing::X_SMALL);
    if groups.is_empty() {
        list = list.child(
            caption(if s.search.text.trim().is_empty() {
                "No sessions yet"
            } else {
                "No matches"
            })
            .padding(spacing::SMALL),
        );
    }
    for group in groups {
        if let Some(project) = group.project {
            let id = project.id.clone();
            let chevron = if group.collapsed {
                theme::icon_map::CHEVRON_RIGHT
            } else {
                theme::icon_map::CHEVRON_DOWN
            };
            let affordance = if group.collapsed {
                "Expand"
            } else {
                "Collapse"
            };
            list = list.child(
                row()
                    .key(format!("project-{id}"))
                    .role("button")
                    .label(format!("{affordance} {}", project.name))
                    .focusable(true)
                    .w_full()
                    .h(layout::sidebar::PROJECT_ROW_HEIGHT)
                    .center_y()
                    .gap(spacing::SMALL)
                    .child(icon(s, chevron, radii::MEDIUM))
                    .child(icon(s, "folder", layout::sidebar::ICON_SIZE))
                    .child(
                        text(&project.name)
                            .font(theme::LABEL)
                            .min_w(0.0)
                            .grow(1.0)
                            .truncate_middle(),
                    )
                    .child(caption(group.sessions.len().to_string()))
                    .on_press(move |s: &mut AppState| {
                        s.sidebar.toggle_project(&id);
                        if !s.fixture {
                            let path = std::path::Path::new(&s.service.tmux.support_dir);
                            if let Err(error) = s.sidebar.save(path) {
                                s.message = Some(format!("Could not save sidebar state: {error}"));
                            }
                        }
                    }),
            );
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
        .w(layout::sidebar::WIDTH)
        .h_full()
        .padding(spacing::SMALL)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::SIDEBAR))
        .border_sides([0.0, borders::THIN, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .child(search)
        .child(list)
        .child(
            button_content("new-session", "New Session")
                .w(layout::toolbar::HEIGHT)
                .h(layout::toolbar::HEIGHT)
                .center()
                .radius(layout::toolbar::HEIGHT / 2.0)
                .child(icon(s, "plus", theme::typography::body::SIZE))
                .on_press_tx(|s: &mut AppState, tx| s.open_create(tx)),
        )
}

fn session_row(s: &AppState, session: &CoreSessionRecord) -> El {
    let id = session.id.clone();
    let selected = s.selected.as_ref() == Some(&id);
    let branch = session
        .worktree
        .as_ref()
        .map(|worktree| worktree.branch_name.as_str())
        .unwrap_or("");
    col()
        .key(format!("session-row-{id}"))
        .label(&session.title)
        .role("button")
        .focusable(true)
        .w_full()
        .min_h(layout::sidebar::ROW_HEIGHT)
        .padding(spacing::X_SMALL)
        .radius(radii::SMALL)
        .fill(if selected {
            color(dark::surfaces::ELEVATED)
        } else {
            rune::Color::TRANSPARENT
        })
        .hover_fill(color(dark::surfaces::ELEVATED))
        .child(
            row()
                .center_y()
                .gap(spacing::X_SMALL)
                .w_full()
                .child(logo(s, session.agent, theme::typography::label::SIZE))
                .child(
                    text(&session.title)
                        .font(rune::TextStyle {
                            weight: theme::typography::heading2::WEIGHT,
                            ..theme::LABEL
                        })
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate(),
                )
                .child(diff_badge(s.diff_stats.get(&id))),
        )
        .child(
            row()
                .center_y()
                .gap(spacing::X_SMALL)
                .w_full()
                .child(badge(session, true))
                .child(
                    caption(branch)
                        .font(theme::MONO_CAPTION)
                        .min_w(0.0)
                        .grow(1.0)
                        .truncate_middle(),
                )
                .child(
                    caption(relative_activity(
                        session.last_active_at_unix_ms,
                        now_unix_ms(),
                    ))
                    .font(theme::MONO_CAPTION),
                ),
        )
        .on_press(move |s: &mut AppState| s.select(id.clone()))
}
