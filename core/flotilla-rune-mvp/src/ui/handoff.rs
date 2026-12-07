use super::*;
use flotilla_core::transcript::handoff::{can_read, DESTINATIONS};

pub(super) fn trigger(s: &AppState, session: &CoreSessionRecord, agent_label: &str) -> El {
    let id = session.id.clone();
    button_content(
        "session-handoff",
        &format!("Agent: {}", session.agent.display_name()),
    )
    .help(format!(
        "{agent_label} · Move this conversation to another agent"
    ))
    .h(23.0)
    .px(spacing::SMALL)
    .gap(5.0)
    .radius(11.5)
    .fill(color(dark::text::INTERACTIVE).alpha(0.10))
    .border(
        borders::HAIRLINE,
        color(dark::text::INTERACTIVE).alpha(0.32),
    )
    .disabled(s.busy)
    .child(logo(s, session.agent, 13.0))
    .child(
        text(session.agent.display_name())
            .font(rune::TextStyle {
                weight: 500.0,
                ..theme::CAPTION
            })
            .max_w(132.0)
            .truncate(),
    )
    .child(icon(s, "chevron-down", 10.0))
    .on_press_tx(move |s: &mut AppState, tx| {
        s.remember_overlay_focus(tx);
        s.handoff = Some(id.clone());
        tx.focus("session-handoff-close", true);
    })
}

pub(super) fn view(s: &AppState) -> El {
    let mut panel = col()
        .key("session-handoff-menu")
        .label("Session handoff")
        .role("dialog")
        .w(300.0)
        .padding(spacing::MEDIUM)
        .gap(spacing::SMALL)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::MEDIUM)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.35))
        .child(
            row()
                .center_y()
                .justify_between()
                .child(text("Hand off conversation").font(theme::LABEL))
                .child(
                    button("session-handoff-close", "Close").on_press_tx(AppState::dismiss_overlay),
                ),
        );
    let Some(session) = s
        .sessions
        .iter()
        .find(|session| Some(&session.id) == s.handoff.as_ref())
    else {
        return panel.child(caption("This session is unavailable."));
    };
    let unavailable = if session.pending_handoff.is_some() {
        Some("The destination agent is starting. The original conversation is kept during probation.")
    } else if !can_read(session.agent) {
        Some("This agent cannot hand off its conversation.")
    } else if session.is_unreadable || (!s.fixture && !s.live.contains(&session.id)) {
        Some("Start or reattach this session before handing it off.")
    } else if !s.fixture
        && session.agent_session_id.is_none()
        && session.agent != AgentKind::CodexCli
    {
        Some("Send a message first so the agent can save a conversation.")
    } else {
        None
    };
    if let Some(reason) = unavailable {
        return panel.child(caption(reason).wrap());
    }

    panel = panel.child(caption("Move the conversation and keep the same session and worktree. The new agent uses its own model and effort defaults.").wrap());
    let destinations: Vec<_> = DESTINATIONS
        .into_iter()
        .filter(|agent| *agent != session.agent && (s.fixture || s.agents.contains(agent)))
        .collect();
    if destinations.is_empty() {
        return panel.child(caption("No other supported agent is installed.").wrap());
    }
    for agent in destinations {
        let id = session.id.clone();
        let label = agent.display_name().to_owned();
        panel = panel.child(
            button_content(format!("session-handoff-{}", agent.case_name()), &label)
                .child(logo(s, agent, 16.0))
                .child(caption(label))
                .on_press_tx(move |s: &mut AppState, tx| {
                    if !s.fixture {
                        s.dismiss_overlay(tx);
                        s.request(Request::Handoff {
                            id: id.clone(),
                            agent,
                        });
                    }
                }),
        );
    }
    panel
}
