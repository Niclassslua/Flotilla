use super::*;
use flotilla_core::{
    agents::agent_descriptor, domain::branch_display_name, session::lifecycle::now_unix_ms,
};
use std::path::Path;

pub(super) fn recovery_state(exit: Option<Option<i32>>, crashed: bool) -> (&'static str, &'static str) {
    let title = if exit.is_some() {
        if crashed {
            "Agent Crashed"
        } else {
            "Agent Exited"
        }
    } else if crashed {
        "Agent Stopped"
    } else {
        "Session Not Running"
    };
    let detail = if exit.is_some() {
        "This agent process has exited."
    } else if crashed {
        "This session is no longer running."
    } else {
        "No terminal process is attached."
    };
    (title, detail)
}

const PILL_FONT: rune::TextStyle = rune::TextStyle::new(14.0, 500.0).family(theme::BODY.family);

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
    let can_restart = s.ready && !s.fixture && !s.busy;
    let restart = |s: &AppState, key| {
        let id = id.clone();
        icon_button(s, key, "Restart", "rotate-ccw")
            .disabled(!can_restart)
            .opacity(if can_restart { 1.0 } else { 0.45 })
            .on_press(move |s: &mut AppState| {
                s.request(Request::Restart {
                    id: id.clone(),
                    fresh: false,
                })
            })
    };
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
            .min_w(0.0)
            .grow(1.0)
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
            .shrink()
            .hover_fill(color(dark::surfaces::ELEVATED))
            .help(format!("Rename {}", session.title))
            .child(
                text(&session.title)
                    .font(rune::TextStyle {
                        size: 12.0,
                        weight: 500.0,
                        ..theme::BODY
                    })
                    .truncate(),
            )
            .on_press_tx(move |s: &mut AppState, tx| {
                s.begin_rename(&rename_id, &rename_title, tx);
            })
    };

    let status = present_status(session.status, session.waiting_reason);
    let status_color = status_ink(status.color);
    let mut identity = row()
        .center_y()
        .gap(6.0)
        .min_w(0.0)
        .grow(1.0)
        .child(
            row()
                .role("status")
                .label(status.label)
                .help(status.label)
                .size(18.0, 18.0)
                .center()
                .radius(9.0)
                .fill(status_color.alpha(0.14))
                .child(status_dot(session, status_color)),
        )
        .child(handoff::trigger(s, session, &agent_label))
        .child(
            row()
                .center_y()
                .gap(spacing::X_SMALL)
                .min_w(0.0)
                .grow(1.0)
                // Mac lockup priority: the title keeps its natural width and the project
                // name only gets what is left, down to a single letter.
                .child(
                    caption(project_name)
                        .color(color(dark::text::MUTED))
                        .truncate()
                        .w(0.0)
                        .grow(1.0)
                        .min_w(12.0)
                        .max_w(rune::text::measure(project_name, &[], theme::CAPTION, None).0.min(132.0)),
                )
                .child(caption("/").color(color(dark::text::MUTED).alpha(0.6)))
                .child(title_control),
        )
        .child(diff_badge(s.diff_stats.get(id)));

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
    if let Some(issue) = &session.linked_issue {
        let label = format!("#{}", issue.number);
        identity = identity.child(
            button("session-linked-issue", &label)
                .help(&issue.title)
                .href(&issue.url),
        );
    }

    // Mac truncation priority: the title and project keep their width; branch and
    // worktree share what is left (status, agent chip, elapsed and actions take ~430).
    let title_width = rune::text::measure(&session.title, &[], rune::TextStyle { size: 12.0, weight: 500.0, ..theme::BODY }, None).0;
    let project_width = rune::text::measure(project_name, &[], theme::CAPTION, None).0.min(132.0);
    let meta_cap = ((s.focus_bar_width - title_width - project_width - 430.0) / 2.0).clamp(0.0, 240.0);
    let meta_cap = if meta_cap < 48.0 { 0.0 } else { meta_cap };
    let mut metadata = row().key("session-metadata").center_y().gap(spacing::SMALL);
    if let Some(worktree) = &session.worktree {
        let branch = branch_display_name(worktree.branch_name.clone());
        metadata = metadata.child(metadata_item(
            s,
            "session-branch",
            "git",
            branch,
            &worktree.branch_name,
            meta_cap,
        ));
    }
    let worktree = branch_display_name(dir_name.to_owned());
    metadata = metadata
        .child(metadata_item(
            s,
            "session-worktree",
            "folder",
            worktree,
            dir_path,
            meta_cap,
        ))
        .child(
            caption(elapsed_since(session.created_at_unix_ms))
                .key("session-elapsed")
                .font(theme::MONO_CAPTION)
                .help("Time since this session was created"),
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
        .px(3.0)
        .radius(8.0)
        .fill(color(dark::surfaces::ELEVATED))
        .child({
            let action_id = id.to_owned();
            button_content("session-actions-button", "Session actions")
                .size(24.0, 24.0)
                .padding(0.0)
                .center()
                .fill(rune::Color::TRANSPARENT)
                .help("Session actions")
                .child(text("⋯").font(theme::LABEL))
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.remember_overlay_focus(tx);
                    s.session_actions = Some(action_id.clone());
                    tx.focus("session-actions-close", true);
                })
        })
        .child({
            let review_id = id.to_owned();
            let review_enabled = review::can_open(s, id);
            bar_action("session-review", "Review", "git")
                .disabled(!review_enabled)
                .opacity(if review_enabled { 1.0 } else { 0.4 })
                .on_press_tx(move |s: &mut AppState, tx| review::open(s, &review_id, tx))
        })
        .child({
            let id = id.to_owned();
            let open = screenshots::is_open(s, &id);
            bar_action("session-screenshots", "Screenshots", "scan")
                .checked(open)
                .fill(if open { color(dark::accent::OCEAN).alpha(0.22) } else { rune::Color::TRANSPARENT })
                .on_press_tx(move |s: &mut AppState, tx| screenshots::toggle(s, &id, tx))
        })
        .child(
            button_content("toggle-diff", "Changes")
                .size(24.0, 24.0)
                .padding(0.0)
                .center()
                .radius(radii::SMALL)
                .help("Changes")
                .checked(s.inspector_open)
                .fill(if s.inspector_open {
                    color(dark::accent::OCEAN).alpha(0.22)
                } else {
                    rune::Color::TRANSPARENT
                })
                .border(
                    if s.inspector_open { borders::THIN } else { 0.0 },
                    color(dark::accent::OCEAN),
                )
                .child(icon(s, "panel-right", 13.0).pixels_tint(color(if s.inspector_open {
                    dark::accent::OCEAN
                } else {
                    dark::text::PRIMARY
                })))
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
        .on_layout(|s: &mut AppState, [_, _, width, _]| s.focus_bar_width = width)
        .child(identity.clip_rounded(0.0))
        .child(metadata)
        .children(super::inspector_checks::focus_badge(s, id))
        .child(actions);

    let mut surface = col()
        .key("terminal-surface")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(spacing::SMALL)
        .fill(color(dark::surfaces::TERMINAL));
    if let Some(terminal) = s
        .terminals
        .get(id)
        .filter(|_| !s.exited_sessions.contains_key(id))
    {
        if let Some(error) = s.terminal_errors.get(id) {
            surface = surface.child(caption(error));
        }
        surface = surface.child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(terminal.element::<AppState>(&agent_descriptor(session.agent).multiline_newline)),
        );
    } else if s.live.contains(id) {
        surface = surface.center().child(caption(
            s.terminal_errors
                .get(id)
                .map(String::as_str)
                .unwrap_or("Connecting to terminal…"),
        ));
    } else {
        let exit = s.exited_sessions.get(id).copied();
        let crashed = exit.is_some_and(|code| code.is_none_or(|value| value != 0))
            || session.status == Some(SessionStatus::Crashed);
        let (title, _) = recovery_state(exit, crashed);
        let description = match exit {
            Some(Some(0)) => format!(
                "{} finished and closed. Restart to continue the conversation.",
                session.agent.display_name()
            ),
            Some(Some(code)) => format!(
                "{} exited with status {code}. Its last output is available below.",
                session.agent.display_name()
            ),
            Some(None) => format!(
                "{} stopped. Its last output is available below.",
                session.agent.display_name()
            ),
            None if crashed => format!(
                "The {} process exited unexpectedly. Review its configuration or restart the session.",
                session.agent.display_name()
            ),
            None => format!(
                "No {} process is attached. Check its executable in Settings, then restart the session.",
                session.agent.display_name()
            ),
        };
        if s.show_output_sessions.contains(id) && exit.is_some() {
            let output_body = if let Some(terminal) = s.terminals.get(id) {
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(terminal.element::<AppState>(&agent_descriptor(session.agent).multiline_newline))
            } else {
                let output = String::from_utf8_lossy(&session.terminal_scrollback);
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
                    )
            };
            surface = surface.child(output_body).child(
                row()
                    .center()
                    .gap(spacing::SMALL)
                    .child(caption(title))
                    .child(restart(s, "restart-exited")),
            );
        } else {
            let mut recovery = row().center().gap(spacing::SMALL);
            let pill = |key: &str, label: &str, glyph: &str| {
                button_content(key, label)
                    .center_y()
                    .gap(6.0)
                    .px(spacing::LARGE)
                    .py(9.0)
                    .radius(18.0)
                    .fill(color(dark::surfaces::ELEVATED))
                    .border(borders::HAIRLINE, color(dark::stroke::SUBTLE))
                    .child(icon(s, glyph, 14.0))
                    .child(text(label).font(PILL_FONT).color(color(dark::text::PRIMARY)))
            };
            if exit.is_some() {
                let show_id = id.clone();
                recovery = recovery.child(
                    pill("show-output", "Show Output", "terminal").on_press(
                        move |s: &mut AppState| {
                            s.show_output_sessions.insert(show_id.clone());
                        },
                    ),
                );
            } else {
                recovery = recovery.child(
                    pill("open-recovery-settings", "Open Settings", "settings")
                        .on_press_tx(AppState::open_settings),
                );
            }
            let restart_pill_id = id.clone();
            // Primary recovery action: solid accent, dimmed but legible when unavailable.
            let restart_pill = button_content("restart-exited", "Restart Session")
                .center_y()
                .gap(6.0)
                .px(spacing::LARGE)
                .py(9.0)
                .radius(18.0)
                .fill(color(dark::accent::OCEAN))
                .hover_fill(color(dark::accent::OCEAN).alpha(0.85))
                .child(icon(s, "rotate-ccw", 14.0).pixels_tint(rune::Color::WHITE))
                .child(text("Restart Session").font(PILL_FONT).color(rune::Color::WHITE))
                .disabled(!can_restart)
                .opacity(if can_restart { 1.0 } else { 0.6 })
                .on_press(move |s: &mut AppState| {
                    s.request(Request::Restart {
                        id: restart_pill_id.clone(),
                        fresh: false,
                    })
                });
            // Mac `DetailColumn` "no live agent" layout: 72 pt tinted circle, 24 pt gaps.
            let tint = color(if crashed { dark::status::CRASHED } else { dark::text::MUTED });
            surface = surface.center().child(
                col()
                    .center()
                    .max_w(504.0)
                    .px(32.0)
                    .gap(24.0)
                    .child(
                        el().size(72.0, 72.0)
                            .center()
                            .radius(36.0)
                            .fill(tint.alpha(0.10))
                            .border(borders::THIN, tint.alpha(0.28))
                            .child(
                                icon(s, if crashed { "alert-triangle" } else { "terminal" }, 24.0)
                                    .pixels_tint(tint),
                            ),
                    )
                    .child(
                        col()
                            .center()
                            .gap(spacing::SMALL)
                            .child(
                                text(title)
                                    .font(rune::TextStyle::new(22.0, 600.0).family(theme::BODY.family)),
                            )
                            .child(
                                text(&description)
                                    .font(rune::TextStyle::new(14.0, 400.0).family(theme::BODY.family))
                                    .color(color(dark::text::SECONDARY))
                                    .align(rune::Align::Center)
                                    .wrap(),
                            ),
                    )
                    .child(recovery.child(restart_pill)),
            );
        }
    }

    frame.child(header).child(
        row().w_full().grow(1.0).min_h(0.0)
            .child(surface.w(0.0).min_w(0.0))
            .children(screenshots::pane(s, id)),
    )
}

pub(super) fn actions(s: &AppState) -> El {
    let Some(id) = s.session_actions.as_ref() else {
        return col();
    };
    let id = id.clone();
    let restart_id = id.clone();
    let fresh_id = id.clone();
    let delete_id = id.clone();
    let reattach_id = id.clone();
    let mut panel = col()
        .key("session-actions")
        .label("Session actions")
        .role("dialog")
        .w(320.0)
        .padding(spacing::LARGE)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(text("Session actions").font(theme::LABEL))
        .child(button("restart-session", "Restart Session").on_press_tx(
            move |s: &mut AppState, tx| {
                s.dismiss_overlay(tx);
                s.request(Request::Restart {
                    id: restart_id.clone(),
                    fresh: false,
                });
            },
        ));
    if !s.live.contains(&id) || s.terminal_errors.contains_key(&id) {
        panel = panel.child(button("reattach-session", "Reattach").on_press_tx(
            move |s: &mut AppState, tx| {
                s.dismiss_overlay(tx);
                s.request(Request::Reattach {
                    id: reattach_id.clone(),
                });
            },
        ));
    }
    panel
        .child(
            button("restart-fresh-session", "Restart Fresh…").on_press_tx(
                move |s: &mut AppState, tx| {
                    s.session_actions = None;
                    s.open_confirmation(Confirmation::RestartFresh(fresh_id.clone()), tx);
                },
            ),
        )
        .child(
            button_content("delete-session", "Delete Session…")
                .w_full()
                .px(spacing::MEDIUM)
                .py(spacing::SMALL)
                .radius(radii::SMALL)
                .fill(color(dark::status::CRASHED).alpha(0.14))
                .border(borders::THIN, color(dark::status::CRASHED).alpha(0.45))
                .child(caption("Delete Session…").color(color(dark::status::CRASHED)))
                .on_press_tx(move |s: &mut AppState, tx| {
                    s.session_actions = None;
                    s.open_confirmation(Confirmation::Delete(delete_id.clone()), tx);
                }),
        )
        .child(button("session-actions-close", "Close").on_press_tx(AppState::dismiss_overlay))
}

fn metadata_item(s: &AppState, key: &str, glyph: &str, value: String, help: &str, cap: f32) -> El {
    let mut item = row()
        .key(key)
        .label(help)
        .help(help)
        .center_y()
        .gap(spacing::X_SMALL)
        .child(icon(s, glyph, 12.0));
    if cap > 0.0 {
        item = item.child(
            caption(value)
                .font(theme::MONO_CAPTION)
                .max_w(cap)
                .truncate_middle(),
        );
    }
    item
}

fn elapsed_since(start_ms: i64) -> String {
    detailed_elapsed(now_unix_ms().saturating_sub(start_ms).max(0) / 1_000)
}

/// Mac `SessionElapsed.detailedSince`: `42s`, `5m`, `3h 12m`, `8d 8h 22m`.
fn detailed_elapsed(seconds: i64) -> String {
    let (minutes, hours) = (seconds / 60, seconds / 3_600);
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3_599 => format!("{minutes}m"),
        3_600..=86_399 => format!("{hours}h {}m", minutes % 60),
        _ => format!("{}d {}h {}m", hours / 24, hours % 24, minutes % 60),
    }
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
    fn elapsed_matches_mac_detailed_format() {
        assert_eq!(detailed_elapsed(42), "42s");
        assert_eq!(detailed_elapsed(5 * 60), "5m");
        assert_eq!(detailed_elapsed(3 * 3_600 + 12 * 60), "3h 12m");
        assert_eq!(detailed_elapsed(8 * 86_400 + 8 * 3_600 + 22 * 60), "8d 8h 22m");
    }

    #[test]
    fn rename_request_updates_session_title_and_preserves_live_set() {
        let dir = std::env::temp_dir().join(format!("rune-session-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = SessionRuntimeConfig::memory_default(&dir);
        cfg.db_path = dir.join("sessions.sqlite").to_string_lossy().into_owned();
        let service = SessionService::start_with_config(cfg);

        let mut sessions = Vec::new();
        while let Ok(update) = service
            .updates
            .recv_timeout(std::time::Duration::from_secs(2))
        {
            if let Update::Ready {
                sessions: ready, ..
            } = update
            {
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
        while let Ok(update) = service
            .updates
            .recv_timeout(std::time::Duration::from_secs(5))
        {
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
        while let Ok(update) = service
            .updates
            .recv_timeout(std::time::Duration::from_secs(5))
        {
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
        state.show_output_sessions.insert(selected_id.clone());
        if let Some(session) = state.sessions.iter_mut().find(|s| s.id == selected_id) {
            session.status = Some(SessionStatus::Crashed);
        }
        let _ = view(&state);
    }

    #[test]
    fn recovery_state_distinguishes_exit_crash_and_unattached() {
        assert_eq!(recovery_state(Some(Some(0)), false).0, "Agent Exited");
        assert_eq!(recovery_state(Some(Some(1)), true).0, "Agent Crashed");
        assert_eq!(recovery_state(None, true).0, "Agent Stopped");
        assert_eq!(recovery_state(None, false).0, "Session Not Running");
    }
}
