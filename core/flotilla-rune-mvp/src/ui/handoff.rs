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
        tx.focus("session-handoff-menu", true);
    })
}

/// A compact menu like the Mac agent chip's: `Running`, then `Hand off to`.
/// Escape and a click outside dismiss it (see `ui::mod`).
pub(super) fn view(s: &AppState) -> El {
    let section = |title: &str| {
        caption(title)
            .font(rune::TextStyle::new(11.0, 600.0).family(theme::BODY.family))
            .color(color(dark::text::MUTED))
            .px(spacing::SMALL)
            .pt(4.0)
    };
    let item = |agent: AgentKind| {
        row()
            .center_y()
            .gap(spacing::SMALL)
            .child(logo(s, agent, 14.0))
            .child(text(agent.display_name()))
    };
    let mut panel = col()
        .key("session-handoff-menu")
        .label("Session handoff")
        .role("menu")
        .focusable(true)
        // Focused only so Escape lands here; a menu shows no ring.
        .focus_border(color(dark::stroke::SUBTLE))
        .w(240.0)
        .padding(5.0)
        .gap(2.0)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::MEDIUM)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .shadow(6.0, 18.0, rune::Color::BLACK.alpha(0.35));
    let Some(session) = s
        .sessions
        .iter()
        .find(|session| Some(&session.id) == s.handoff.as_ref())
    else {
        return panel.child(caption("This session is unavailable.").padding(spacing::SMALL));
    };
    panel = panel
        .child(section("Running"))
        .child(item(session.agent).px(spacing::SMALL).py(5.0).opacity(0.6))
        .child(el().w_full().h(borders::HAIRLINE).my(3.0).fill(color(dark::stroke::SUBTLE)));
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
    let destinations: Vec<_> = DESTINATIONS
        .into_iter()
        .filter(|agent| *agent != session.agent && (s.fixture || s.agents.contains(agent)))
        .collect();
    let reason = unavailable.or(destinations
        .is_empty()
        .then_some("No other agent can continue this session."));
    if let Some(reason) = reason {
        return panel.child(caption(reason).px(spacing::SMALL).py(5.0).wrap());
    }
    panel = panel.child(section("Hand off to"));
    for agent in destinations {
        let id = session.id.clone();
        panel = panel.child(
            item(agent)
                .key(format!("session-handoff-{}", agent.case_name()))
                .label(agent.display_name())
                .role("menuitem")
                .focusable(true)
                .w_full()
                .px(spacing::SMALL)
                .py(5.0)
                .radius(radii::SMALL)
                .hover_fill(color(dark::accent::OCEAN).alpha(0.85))
                .focus_border(color(dark::accent::OCEAN))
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
