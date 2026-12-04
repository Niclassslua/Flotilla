use super::*;
use flotilla_core::{agents::agent_descriptor, domain::branch_display_name};
use std::path::Path;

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
    let restart_id = id.clone();
    let fresh_id = id.clone();
    let delete_id = id.clone();
    let rename_id = id.clone();
    let rename_title = session.title.clone();

    let mut agent_label = session.agent.display_name().to_owned();
    if let Some(model) = &session.model {
        agent_label.push_str(&format!(" · {model}"));
    }
    if let Some(effort) = session.effort {
        agent_label.push_str(&format!(
            " · {}",
            agent_descriptor(session.agent).effort_label(effort)
        ));
    }

    let project_name = session
        .project_id
        .as_ref()
        .and_then(|pid| s.projects.iter().find(|p| &p.id == pid))
        .map_or("General", |p| p.name.as_str());

    let title_control = if s.rename_session.as_deref() == Some(id.as_str()) {
        text_input(&s.rename_title, theme::LABEL)
            .key("session-title-field")
            .label("Session name")
            .single_line()
            .min_w(80.0)
            .max_w(220.0)
            .px(spacing::X_SMALL)
            .py(2.0)
            .fill(color(dark::surfaces::ELEVATED))
            .radius(radii::SMALL)
            .border(borders::THIN, color(dark::accent::OCEAN))
            .color(color(dark::text::PRIMARY))
            .on_edit(|s: &mut AppState| &mut s.rename_title)
            .on_input_key(|s: &mut AppState, event, tx| match event.key {
                rune::Key::Enter => {
                    s.commit_rename(tx);
                    true
                }
                rune::Key::Escape => {
                    s.cancel_rename(tx);
                    true
                }
                _ => false,
            })
    } else {
        button_content("session-title", &session.title)
            .fill(rune::Color::TRANSPARENT)
            .px(spacing::X_SMALL)
            .py(2.0)
            .min_w(0.0)
            .help("Rename this session")
            .child(
                text(&session.title)
                    .font(theme::LABEL)
                    .max_w(180.0)
                    .truncate(),
            )
            .on_press_tx(move |s: &mut AppState, tx| {
                s.begin_rename(&rename_id, &rename_title, tx);
            })
    };

    let mut identity = row()
        .center_y()
        .gap(6.0)
        .min_w(0.0)
        .grow(1.0)
        .child(badge(session, true))
        .child(
            row()
                .center_y()
                .gap(5.0)
                .px(6.0)
                .py(3.0)
                .radius(radii::SMALL)
                .fill(color(dark::surfaces::ELEVATED))
                .border(borders::THIN, color(dark::stroke::SUBTLE))
                .child(logo(s, session.agent, 13.0))
                .child(
                    caption(agent_label)
                        .color(color(dark::text::PRIMARY))
                        .max_w(160.0)
                        .truncate(),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(spacing::X_SMALL)
                .min_w(0.0)
                .child(
                    caption(project_name)
                        .color(color(dark::text::MUTED))
                        .max_w(90.0)
                        .truncate(),
                )
                .child(caption("/").color(color(dark::text::MUTED).alpha(0.6)))
                .child(title_control),
        )
        .child(diff_badge(s.diff_stats.get(id)));

    if let Some(worktree) = &session.worktree {
        let branch = branch_display_name(worktree.branch_name.clone());
        identity = identity.child(
            row()
                .key("session-branch")
                .center_y()
                .gap(spacing::X_SMALL)
                .min_w(0.0)
                .child(icon(s, "git", 11.0))
                .child(
                    caption(branch)
                        .font(theme::MONO_CAPTION)
                        .max_w(110.0)
                        .truncate_middle(),
                ),
        );
    }

    let dir_path = session
        .worktree
        .as_ref()
        .map_or(session.working_directory.as_str(), |w| {
            w.worktree_path.as_str()
        });
    let dir_name = Path::new(dir_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(dir_path);
    let worktree_label = branch_display_name(dir_name.to_owned());
    identity = identity.child(
        row()
            .key("session-worktree")
            .center_y()
            .gap(spacing::X_SMALL)
            .min_w(0.0)
            .child(icon(s, "folder", 11.0))
            .child(
                caption(worktree_label)
                    .font(theme::MONO_CAPTION)
                    .max_w(90.0)
                    .truncate_middle(),
            ),
    );

    let bar_action = |key: &str, label: &str, name: &str| {
        button_content(key, label)
            .size(24.0, 24.0)
            .padding(0.0)
            .center()
            .fill(rune::Color::TRANSPARENT)
            .help(label)
            .child(icon(s, name, 13.0))
    };

    let actions = row()
        .center_y()
        .gap(2.0)
        .child(
            bar_action("reattach-session", "Reattach", "plug").on_press(
                move |s: &mut AppState| {
                    s.request(Request::Reattach {
                        id: reattach_id.clone(),
                    })
                },
            ),
        )
        .child(
            bar_action("restart-session", "Restart", "rotate-ccw").on_press(
                move |s: &mut AppState| {
                    s.request(Request::Restart {
                        id: restart_id.clone(),
                        fresh: false,
                    })
                },
            ),
        )
        .child(
            bar_action("restart-fresh-session", "Restart Fresh", "rotate-ccw").on_press_tx(
                move |s: &mut AppState, tx| {
                    s.open_confirmation(Confirmation::RestartFresh(fresh_id.clone()), tx);
                },
            ),
        )
        .child(
            bar_action("delete-session", "Delete", theme::icon_map::TRASH).on_press_tx(
                move |s: &mut AppState, tx| {
                    s.open_confirmation(Confirmation::Delete(delete_id.clone()), tx);
                },
            ),
        )
        .child(
            bar_action("toggle-diff", "Changes", "panel-right")
                .checked(s.inspector_open)
                .fill(if s.inspector_open {
                    color(dark::surfaces::ELEVATED)
                } else {
                    rune::Color::TRANSPARENT
                })
                .on_press_tx(inspector::toggle),
        );

    let header = row()
        .key("session-header")
        .w_full()
        .h(34.0)
        .center_y()
        .gap(spacing::MEDIUM)
        .pl(spacing::MEDIUM)
        .pr(spacing::SMALL)
        .fill(color(dark::surfaces::PANEL))
        .border_sides([0.0, 0.0, borders::THIN, 0.0], color(dark::stroke::SUBTLE))
        .child(identity)
        .child(actions);

    let mut surface = col()
        .key("terminal-surface")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(spacing::SMALL)
        .fill(color(dark::surfaces::TERMINAL));
    if let Some((_, terminal)) = s.terminal.as_ref().filter(|(tid, _)| tid == id) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Action, Request, SessionService, Update};
    use crate::fixture_bytes;
    use flotilla_core::{
        domain::{AgentKind, SessionMode, SessionStatus},
        session::lifecycle::{CreateSessionInput, SessionRuntimeConfig},
    };
    use std::collections::HashSet;

    #[test]
    fn rename_request_updates_session_title_and_preserves_live_set() {
        let dir = std::env::temp_dir().join(format!("rune-session-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = SessionRuntimeConfig::memory_default(&dir);
        cfg.db_path = dir.join("sessions.sqlite").to_string_lossy().into_owned();
        let service = SessionService::start_with_config(cfg);

        let mut sessions = Vec::new();
        while let Ok(update) = service.updates.recv_timeout(std::time::Duration::from_secs(2)) {
            if let Update::Ready { sessions: ready, .. } = update {
                sessions = ready;
                break;
            }
        }
        assert!(sessions.is_empty());

        service
            .send(Request::Create(CreateSessionInput {
                id: Some("rename-1".into()),
                title: "Initial title".into(),
                goal: "Test rename".into(),
                agent: AgentKind::CodexCli,
                model: None,
                effort: None,
                project_id: None,
                working_directory: dir.to_string_lossy().into_owned(),
                use_new_worktree: false,
                branch_name: None,
                starting_mode: SessionMode::Act,
                auto_start: false,
            }))
            .unwrap();

        let mut created = None;
        while let Ok(update) = service.updates.recv_timeout(std::time::Duration::from_secs(5)) {
            if let Update::Batch {
                action: Some(Action::Create),
                sessions,
                ..
            } = update
            {
                created = sessions.into_iter().find(|s| s.id == "rename-1");
                break;
            }
        }
        let mut record = created.expect("created session");
        record.title = "Renamed title".into();
        service.send(Request::Rename(record)).unwrap();

        let mut renamed = None;
        while let Ok(update) = service.updates.recv_timeout(std::time::Duration::from_secs(5)) {
            if let Update::Batch {
                action: Some(Action::Rename),
                sessions,
                ..
            } = update
            {
                renamed = sessions.into_iter().find(|s| s.id == "rename-1");
                break;
            }
        }
        assert_eq!(renamed.map(|s| s.title), Some("Renamed title".into()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn focus_view_renders_fixture_and_rename_states() {
        let fleet = flotilla_core::present::fixture::load(fixture_bytes("mixed-statuses").unwrap())
            .unwrap();
        let mut state = AppState::with_service(SessionService::fixture(fleet));
        state.fixture = true;
        while let Ok(update) = state.service.updates.try_recv() {
            state.apply_update(update);
        }
        let selected_id = state.selected.clone().expect("fixture selects a session");
        let _ = view(&state);

        state.rename_session = Some(selected_id.clone());
        state.rename_title = TextEdit::new("Editing title");
        let _ = view(&state);

        state.rename_session = None;
        state.live = HashSet::from([selected_id.clone()]);
        let _ = view(&state);

        state.live.clear();
        state.show_output = true;
        if let Some(session) = state.sessions.iter_mut().find(|s| s.id == selected_id) {
            session.status = Some(SessionStatus::Crashed);
        }
        let _ = view(&state);
    }
}

