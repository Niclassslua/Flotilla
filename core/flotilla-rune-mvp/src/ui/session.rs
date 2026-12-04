use super::*;
use flotilla_core::agents::agent_descriptor;

pub(super) fn view(s: &AppState) -> El {
    let frame = col().key("session-view").grow(1.0).min_w(0.0).h_full();
    let Some(session) = s
        .sessions
        .iter()
        .find(|session| Some(&session.id) == s.selected.as_ref())
    else {
        return frame.center().child(caption("Select a session"));
    };
    let id = &session.id;
    let restart = |s: &AppState, key| {
        let id = id.clone();
        icon_button(s, key, "Restart", "rotate-ccw").on_press(move |s: &mut AppState| {
            s.request(Request::Restart {
                id: id.clone(),
                fresh: false,
            })
        })
    };
    let reattach_id = id.clone();
    let fresh_id = id.clone();
    let delete_id = id.clone();
    let mut name = session.agent.display_name().to_owned();
    if let Some(model) = &session.model {
        name.push_str(&format!(" · {model}"));
    }
    if let Some(effort) = session.effort {
        name.push_str(&format!(
            " · {}",
            agent_descriptor(session.agent).effort_label(effort)
        ));
    }
    let header = row()
        .key("session-header")
        .w_full()
        .h(layout::toolbar::HEIGHT)
        .center_y()
        .gap(spacing::SMALL)
        .padding(spacing::X_SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE))
        .child(badge(session, false))
        .child(
            text(&session.title)
                .font(theme::LABEL)
                .key("session-title")
                .min_w(0.0)
                .grow(1.0)
                .truncate(),
        )
        .child(
            row()
                .center_y()
                .gap(spacing::X_SMALL)
                .padding(spacing::X_SMALL)
                .radius(radii::MEDIUM)
                .fill(color(dark::surfaces::ELEVATED))
                .child(logo(s, session.agent, theme::typography::label::SIZE))
                .child(
                    caption(name)
                        .max_w(layout::terminal::MIN_HEIGHT / 2.0)
                        .truncate(),
                ),
        )
        .child(diff_badge(s.diff_stats.get(id)))
        .child(
            icon_button(s, "reattach-session", "Reattach", "plug").on_press(
                move |s: &mut AppState| {
                    s.request(Request::Reattach {
                        id: reattach_id.clone(),
                    })
                },
            ),
        )
        .child(restart(s, "restart-session"))
        .child(
            icon_button(s, "restart-fresh-session", "Restart Fresh", "rotate-ccw").on_press(
                move |s: &mut AppState| {
                    if !s.busy {
                        s.confirmation = Some(Confirmation::RestartFresh(fresh_id.clone()));
                    }
                },
            ),
        )
        .child(
            icon_button(s, "toggle-diff", "Diff", "panel-right").on_press(|s: &mut AppState| {
                s.inspector_open = !s.inspector_open;
                if s.inspector_open {
                    s.refresh_diff();
                }
            }),
        )
        .child(
            icon_button(s, "delete-session", "Delete", theme::icon_map::TRASH).on_press(
                move |s: &mut AppState| {
                    if !s.busy {
                        s.confirmation = Some(Confirmation::Delete(delete_id.clone()));
                    }
                },
            ),
        );
    let mut surface = col()
        .key("terminal-surface")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(spacing::SMALL)
        .fill(color(dark::surfaces::TERMINAL));
    if let Some((terminal_id, terminal)) = &s.terminal {
        if terminal_id == id {
            if let Some(error) = &s.terminal_error {
                surface = surface.child(caption(error));
            }
            surface = surface.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(terminal.element::<AppState>()),
            );
        }
    } else if s.live.contains(id) {
        surface = surface.center().child(caption(
            s.terminal_error
                .as_deref()
                .unwrap_or("Connecting to terminal…"),
        ));
    } else {
        let label = if session.status.is_some() {
            "Agent Exited"
        } else {
            "Agent has not started"
        };
        surface = surface.child(
            row()
                .w_full()
                .center_y()
                .gap(spacing::SMALL)
                .padding(spacing::SMALL)
                .fill(color(dark::surfaces::PANEL))
                .radius(radii::MEDIUM)
                .child(text(label).grow(1.0))
                .child(
                    button(
                        "show-output",
                        if s.show_output {
                            "Hide Output"
                        } else {
                            "Show Output"
                        },
                    )
                    .on_press(|s: &mut AppState| s.show_output = !s.show_output),
                )
                .child(restart(s, "restart-exited")),
        );
        if s.show_output {
            let output = String::from_utf8_lossy(&session.terminal_scrollback);
            surface = surface.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec::default())
                    .child(
                        caption(if output.is_empty() {
                            "No output available"
                        } else {
                            &output
                        })
                        .font(theme::MONO_CAPTION)
                        .selectable(true)
                        .wrap(),
                    ),
            );
        }
    }
    frame.child(header).child(surface)
}
