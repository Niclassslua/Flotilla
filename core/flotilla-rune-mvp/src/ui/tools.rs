//! Mac `StartupCheckViewModel` / `StartupWarningBanner`: which command-line tools Flotilla
//! can find, a dismissible banner when some are missing, and Settings' Supporting Tools.

use super::*;
use flotilla_core::{domain::AgentKind, runtime::path::locate_executable_in};

/// Git is required; tmux and gh are optional enhancements.
pub(crate) const TOOLS: [&str; 3] = ["git", "gh", "tmux"];

/// Before the user chooses agents in onboarding, the Mac only nags about these.
const WATCHED_AGENTS: [AgentKind; 2] = [AgentKind::ClaudeCode, AgentKind::CodexCli];

#[derive(Default)]
pub(crate) struct Tools {
    /// `(name, resolved path)` for each of `TOOLS`.
    pub(crate) found: Vec<(&'static str, Option<String>)>,
    pub(crate) dismissed: bool,
    /// Set by the test override: only the simulated tools count, agents are not checked.
    pub(crate) pinned: bool,
}

impl Tools {
    pub(crate) fn scan() -> Self {
        // `FLOTILLA_RUNE_SIMULATE_MISSING_TOOLS=gh,tmux` (or `none`) pins the result for tests,
        // like the Mac's `UI_TESTING_SIMULATE_MISSING_TOOLS`.
        let simulated = std::env::var("FLOTILLA_RUNE_SIMULATE_MISSING_TOOLS").ok();
        let (path, home) = (std::env::var("PATH").unwrap_or_default(), std::env::var("HOME").unwrap_or_default());
        let found = TOOLS
            .iter()
            .map(|&name| {
                let simulated_missing = simulated.as_deref().is_some_and(|list| list.split(',').any(|m| m == name));
                let location = (!simulated_missing)
                    .then(|| locate_executable_in(name, &path, &home, &[]))
                    .flatten()
                    .or_else(|| (simulated.is_some() && !simulated_missing).then(|| name.to_owned()));
                (name, location)
            })
            .collect();
        Self { found, dismissed: false, pinned: simulated.is_some() }
    }
}

/// Banner items: missing tools, then watched agents that aren't installed.
pub(crate) fn missing(tools: &Tools, installed_agents: &[AgentKind], watched: &[AgentKind]) -> Vec<String> {
    tools
        .found
        .iter()
        .filter(|(_, location)| location.is_none())
        .map(|(name, _)| (*name).to_owned())
        .chain(
            watched
                .iter()
                .filter(|agent| !tools.pinned && !installed_agents.contains(agent))
                .map(|agent| agent.display_name().to_owned()),
        )
        .collect()
}

pub(super) fn banner(s: &AppState) -> Option<El> {
    if s.fixture || !s.ready || s.tools.dismissed {
        return None;
    }
    let defaults = &s.settings.values.session_defaults;
    let watched = if defaults.enabled_agent_raw_values.is_some() {
        flotilla_core::onboarding::enabled_agents(defaults)
    } else {
        WATCHED_AGENTS.to_vec()
    };
    let items = missing(&s.tools, &s.agents, &watched);
    if items.is_empty() {
        return None;
    }
    let warning = color(dark::status::WAITING);
    Some(
        row()
            .key("startup-warning")
            .w_full()
            .center_y()
            .gap(spacing::SMALL)
            .px(12.0)
            .py(spacing::SMALL)
            .fill(warning.alpha(0.15))
            .child(icon(s, "alert-triangle", 14.0).pixels_tint(warning))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text("Some command-line tools are unavailable")
                            .font(rune::TextStyle::new(13.0, 600.0).family(theme::BODY.family)),
                    )
                    .child(
                        caption(items.join(" · "))
                            .key("startup-warning-banner")
                            .label(&format!("Missing command-line tools: {}", items.join(", ")))
                            .color(color(dark::text::SECONDARY))
                            .wrap(),
                    )
                    .child(
                        caption("Install them, or set an agent's executable path in Settings › Agents.")
                            .color(color(dark::text::MUTED))
                            .wrap(),
                    ),
            )
            .child(
                button("startup-warning-dismiss", "Dismiss")
                    .on_press(|s: &mut AppState| s.tools.dismissed = true),
            ),
    )
}

/// Settings › Agents › Supporting Tools rows: a dot, then the path or "Not found".
pub(super) fn status_rows(s: &AppState) -> Vec<El> {
    s.tools
        .found
        .iter()
        .map(|(name, location)| {
            let found = location.is_some();
            row()
                .key(format!("settings-tool-{name}"))
                .w_full()
                .min_h(36.0)
                .center_y()
                .justify_between()
                .gap(spacing::MEDIUM)
                .px(spacing::MEDIUM)
                .py(spacing::SMALL)
                .child(text(*name).font(rune::TextStyle::new(13.0, 400.0).family(theme::BODY.family)))
                .child(
                    row()
                        .center_y()
                        .gap(7.0)
                        .min_w(0.0)
                        .child(el().size(7.0, 7.0).radius(3.5).fill(color(if found {
                            dark::accent::OCEAN
                        } else {
                            dark::text::MUTED
                        })))
                        .child(
                            caption(location.as_deref().unwrap_or("Not found"))
                                .font(theme::MONO_CAPTION)
                                .color(color(if found { dark::text::PRIMARY } else { dark::text::SECONDARY }))
                                .selectable(true)
                                .truncate_middle(),
                        ),
                )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_lists_tools_then_watched_agents_only() {
        let tools = Tools {
            found: vec![("git", Some("/usr/bin/git".into())), ("gh", None), ("tmux", None)],
            dismissed: false,
            pinned: false,
        };
        assert_eq!(missing(&tools, &[AgentKind::ClaudeCode], &WATCHED_AGENTS), ["gh", "tmux", "Codex CLI"]);
        assert_eq!(
            missing(&Tools { found: vec![("git", Some("git".into()))], dismissed: false, pinned: false }, &WATCHED_AGENTS, &WATCHED_AGENTS),
            Vec::<String>::new(),
            "OpenCode and other optional agents are never nagged about"
        );
    }
}
