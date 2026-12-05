use super::*;
use flotilla_core::transcript::handoff::{can_read, DESTINATIONS};

pub(super) fn trigger(s: &AppState, session: &CoreSessionRecord, agent_label: &str) -> El {
    let id = session.id.clone();
    button_content(
        "session-handoff",
        &format!("Agent: {}", session.agent.display_name()),
    )
    .help("Move this conversation to another agent")
    .gap(5.0)
    .disabled(s.busy)
    .child(logo(s, session.agent, 13.0))
    .child(caption(agent_label).max_w(160.0).truncate())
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
        .w(420.0)
        .padding(spacing::X_LARGE)
        .gap(spacing::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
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
    for agent in DESTINATIONS
        .into_iter()
        .filter(|agent| *agent != session.agent)
    {
        let id = session.id.clone();
        let installed = s.fixture || s.agents.contains(&agent);
        let label = if installed {
            agent.display_name().to_owned()
        } else {
            format!("{} · executable unavailable", agent.display_name())
        };
        panel = panel.child(
            button_content(format!("session-handoff-{}", agent.case_name()), &label)
                .disabled(!installed)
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
