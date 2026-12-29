use super::*;
use crate::ui::shell::ProjectTool;
use flotilla_core::{
    domain::AgentKind,
    transcript::handoff::{can_read, DESTINATIONS},
};
use rune::Tx;

#[derive(Default)]
pub(crate) struct PaletteState {
    pub open: bool,
    pub query: TextEdit,
    pub selected_index: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteSection {
    Navigation,
    Handoff,
    Projects,
    Sessions,
}

impl PaletteSection {
    fn title(self) -> &'static str {
        match self {
            Self::Navigation => "NAVIGATION",
            Self::Handoff => "HANDOFF",
            Self::Projects => "PROJECTS",
            Self::Sessions => "ACTIVE SESSIONS",
        }
    }
}

#[derive(Clone)]
pub(crate) enum PaletteAction {
    NewSession,
    Navigate(Destination),
    FocusTerminal,
    SelectSession(String),
    Handoff { id: String, agent: AgentKind },
    OpenSettings,
    Onboarding,
    Presentation(super::shell::Presentation),
    Share(String),
    SharedSessions(Option<String>),
}

pub(crate) struct PaletteItem {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub icon: &'static str,
    pub section: PaletteSection,
    pub enabled: bool,
    pub action: PaletteAction,
}

pub(crate) fn entries(s: &AppState) -> Vec<PaletteItem> {
    let q = s.palette.query.text.trim().to_lowercase();
    let matches_text = |a: &str, b: &str| {
        q.is_empty() || a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q)
    };

    let active_project_id = s.active_project().map(|project| project.id.clone());
    let has_terminal = s.selected_terminal().is_some();

    let mut items = Vec::new();

    let mut push_cmd = |key: &str,
                        title: &str,
                        subtitle: &str,
                        icon: &'static str,
                        enabled: bool,
                        action: PaletteAction| {
        if matches_text(title, subtitle) {
            items.push(PaletteItem {
                key: format!("palette-command-{key}"),
                title: title.to_owned(),
                subtitle: subtitle.to_owned(),
                icon,
                section: PaletteSection::Navigation,
                enabled,
                action,
            });
        }
    };

    push_cmd(
        "new-session",
        "New session",
        "Launch an agent in a checkout or worktree",
        "plus",
        s.ready && !s.fixture && !s.busy,
        PaletteAction::NewSession,
    );
    push_cmd(
        "show-home",
        "Go to Home",
        "Attention, activity and projects",
        "home",
        true,
        PaletteAction::Navigate(Destination::Home),
    );
    push_cmd(
        "all-sessions",
        "All Sessions",
        "Show the entire fleet",
        "grid",
        true,
        PaletteAction::Navigate(Destination::AllSessions),
    );
    for list in flotilla_core::present::sidebar::FleetSmartList::ALL {
        push_cmd(
            list.slug(),
            list.title(),
            "Show matching sessions",
            "grid",
            true,
            PaletteAction::Navigate(Destination::SmartList(list)),
        );
    }
    push_cmd(
        "open-terminal",
        "Open Terminal",
        "Focus the selected session's terminal",
        "play",
        has_terminal,
        PaletteAction::FocusTerminal,
    );
    for (key, title, subtitle, icon, tool) in [
        (
            "open-git",
            "Open Git",
            "Project-wide history, graph, and branches",
            "git",
            ProjectTool::Git,
        ),
        (
            "open-issues",
            "Open Issues",
            "The project's GitHub issues",
            "issues",
            ProjectTool::Issues,
        ),
        (
            "open-files",
            "Open Files",
            "Browse the project's root checkout",
            "folder",
            ProjectTool::Files,
        ),
        (
            "open-skills",
            "Open Skills",
            "Agent skills available to this project",
            "skills",
            ProjectTool::Skills,
        ),
        (
            "open-rules",
            "Open Rules",
            "Project instructions and rules",
            "rules",
            ProjectTool::Rules,
        ),
    ] {
        let dest = active_project_id
            .clone()
            .map(|id| Destination::ProjectTool(id, tool))
            .unwrap_or(Destination::Home);
        push_cmd(
            key,
            title,
            subtitle,
            icon,
            active_project_id.is_some(),
            PaletteAction::Navigate(dest),
        );
    }

    push_cmd(
        "shared-sessions",
        if active_project_id.is_some() { "Import Shared Session…" } else { "Open Shared Session…" },
        "Read or take over a session a teammate shared",
        "users",
        s.ready && !s.fixture,
        PaletteAction::SharedSessions(active_project_id.clone()),
    );
    if let Some(session) = s.selected.as_ref().and_then(|id| s.sessions.iter().find(|row| &row.id == id)) {
        push_cmd(
            "share-session",
            if session.share.is_some() { "Update Share…" } else { "Share Session…" },
            "Share this session through the repository's origin",
            "share",
            super::share::unavailable_reason(s, session).is_none(),
            PaletteAction::Share(session.id.clone()),
        );
    }
    push_cmd(
        "show-grid",
        "Show session grid",
        "Tile every live terminal",
        "grid",
        true,
        PaletteAction::Presentation(super::shell::Presentation::Grid),
    );
    push_cmd(
        "show-board",
        "Show Kanban board",
        "Visualize sessions on a Kanban board",
        "board",
        true,
        PaletteAction::Presentation(super::shell::Presentation::Board),
    );
    push_cmd(
        "open-settings",
        "Open Settings",
        "Configure agents, sessions, and worktrees",
        "settings",
        true,
        PaletteAction::OpenSettings,
    );
    push_cmd(
        "onboarding",
        "Welcome to Flotilla (Beta)…",
        "Replay the first-run tour and setup",
        "sparkles",
        s.ready && !s.busy,
        PaletteAction::Onboarding,
    );

    if let Some(session) = s
        .selected
        .as_ref()
        .and_then(|id| s.sessions.iter().find(|row| &row.id == id))
    {
        if can_read(session.agent) && session.pending_handoff.is_none() {
            let enabled = s.ready
                && !s.fixture
                && !s.busy
                && s.live.contains(&session.id)
                && session.agent_session_id.is_some();
            for agent in DESTINATIONS {
                if agent == session.agent {
                    continue;
                }
                let title = format!("Handoff to {}", agent.display_name());
                let subtitle = format!("Move {} to {}", session.title, agent.display_name());
                if matches_text(&title, &subtitle) {
                    items.push(PaletteItem {
                        key: format!("palette-handoff-{}", agent.case_name()),
                        title,
                        subtitle,
                        icon: "arrow-right",
                        section: PaletteSection::Handoff,
                        enabled,
                        action: PaletteAction::Handoff {
                            id: session.id.clone(),
                            agent,
                        },
                    });
                }
            }
        }
    }

    for project in &s.projects {
        if matches_text(&project.name, &project.root_path) {
            items.push(PaletteItem {
                key: format!("palette-project-{}", project.id),
                title: project.name.clone(),
                subtitle: project.root_path.clone(),
                icon: "folder",
                section: PaletteSection::Projects,
                enabled: true,
                action: PaletteAction::Navigate(Destination::Project(project.id.clone())),
            });
        }
    }

    for session in &s.sessions {
        let subtitle = if session.goal.trim().is_empty() {
            session.agent.display_name().to_owned()
        } else {
            format!("{} · {}", session.agent.display_name(), session.goal)
        };
        if q.is_empty()
            || session.title.to_lowercase().contains(&q)
            || session.goal.to_lowercase().contains(&q)
            || session.agent.display_name().to_lowercase().contains(&q)
        {
            items.push(PaletteItem {
                key: format!("palette-session-{}", session.id),
                title: session.title.clone(),
                subtitle,
                icon: "play",
                section: PaletteSection::Sessions,
                enabled: true,
                action: PaletteAction::SelectSession(session.id.clone()),
            });
        }
    }

    items
}

pub(crate) fn clamp_selection(s: &mut AppState) {
    let items = entries(s);
    if items.is_empty() {
        s.palette.selected_index = 0;
        return;
    }
    if s.palette.selected_index < items.len() && items[s.palette.selected_index].enabled {
        return;
    }
    s.palette.selected_index = items.iter().position(|item| item.enabled).unwrap_or(0);
}

pub(crate) fn move_selection(s: &mut AppState, delta: isize) {
    clamp_selection(s);
    let items = entries(s);
    if items.is_empty() {
        return;
    }
    let len = items.len() as isize;
    let mut idx = s.palette.selected_index.min(items.len() - 1) as isize;
    for _ in 0..items.len() {
        idx = (idx + delta).clamp(0, len - 1);
        if items[idx as usize].enabled {
            s.palette.selected_index = idx as usize;
            return;
        }
        if (delta < 0 && idx == 0) || (delta > 0 && idx == len - 1) {
            break;
        }
    }
}

pub(crate) fn activate_selected(s: &mut AppState, tx: &mut Tx) -> bool {
    clamp_selection(s);
    let items = entries(s);
    let Some(item) = items.get(s.palette.selected_index) else {
        return false;
    };
    if !item.enabled {
        return false;
    }
    execute(s, item.action.clone(), tx);
    true
}

fn execute(s: &mut AppState, action: PaletteAction, tx: &mut Tx) {
    match action {
        PaletteAction::NewSession => {
            s.open_create(tx);
        }
        PaletteAction::Navigate(destination) => {
            s.dismiss_overlay(tx);
            s.navigate(destination);
        }
        PaletteAction::FocusTerminal => {
            s.dismiss_overlay(tx);
            if s.selected_terminal().is_some() {
                tx.focus("session-terminal", true);
            }
        }
        PaletteAction::SelectSession(id) => {
            let exists = s.sessions.iter().any(|session| session.id == id);
            s.dismiss_overlay(tx);
            if exists {
                s.select(id);
                if s.selected_terminal().is_some() {
                    tx.focus("session-terminal", true);
                }
            }
        }
        PaletteAction::Handoff { id, agent } => {
            s.dismiss_overlay(tx);
            s.request(Request::Handoff { id, agent });
        }
        PaletteAction::OpenSettings => s.open_settings(tx),
        PaletteAction::Share(id) => {
            s.dismiss_overlay(tx);
            super::share::open_share(s, &id, tx);
        }
        PaletteAction::SharedSessions(project) => {
            s.dismiss_overlay(tx);
            super::share::open_import(s, project, tx);
        }
        PaletteAction::Onboarding => super::onboarding::reopen(s, tx),
        PaletteAction::Presentation(presentation) => {
            s.dismiss_overlay(tx);
            if !s.destination.is_collection() {
                s.navigate(Destination::AllSessions);
            }
            s.set_presentation(presentation);
        }
    }
}

pub(super) fn view(s: &AppState) -> El {
    let items = entries(s);
    let selected = if items
        .get(s.palette.selected_index)
        .is_some_and(|item| item.enabled)
    {
        s.palette.selected_index
    } else {
        items.iter().position(|item| item.enabled).unwrap_or(0)
    };

    let search_row = row()
        .w_full()
        .center_y()
        .gap(spacing::SMALL)
        .padding(spacing::MEDIUM)
        .border_sides(
            [0.0, 0.0, borders::HAIRLINE, 0.0],
            color(dark::stroke::SUBTLE),
        )
        .child(icon(s, "search", layout::sidebar::ICON_SIZE))
        .child(
            col().grow(1.0).min_w(0.0).child(
                field(
                    &s.palette.query,
                    "palette-search",
                    "Search commands and sessions",
                )
                .single_line()
                .border(0.0, rune::Color::TRANSPARENT)
                .fill(rune::Color::TRANSPARENT)
                .on_edit(|s: &mut AppState| {
                    s.palette.selected_index = 0;
                    &mut s.palette.query
                }),
            ),
        )
        .child(button("palette-dismiss", "esc").on_press_tx(AppState::dismiss_overlay));

    let mut list = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(spacing::SMALL)
        .px(spacing::SMALL)
        .gap(1.0)
        .scroll(rune::ScrollSpec::default());

    if items.is_empty() {
        list = list.child(
            col()
                .key("palette-empty")
                .w_full()
                .center()
                .padding(spacing::X_LARGE)
                .child(caption("No matching commands, projects, or sessions.")),
        );
    } else {
        let mut last_section: Option<PaletteSection> = None;
        for (idx, item) in items.into_iter().enumerate() {
            if last_section != Some(item.section) {
                last_section = Some(item.section);
                list = list.child(
                    caption(item.section.title())
                        .color(color(dark::text::SECONDARY))
                        .px(spacing::MEDIUM)
                        .pt(spacing::SMALL)
                        .pb(spacing::X_SMALL),
                );
            }
            let is_selected = item.enabled && idx == selected;
            let icon_tint = color(match item.section {
                PaletteSection::Navigation => dark::text::INTERACTIVE,
                PaletteSection::Handoff => dark::accent::OCEAN,
                PaletteSection::Projects => dark::accent::CYAN,
                PaletteSection::Sessions => dark::accent::SIGNAL,
            });
            let action = item.action;
            let mut entry = button_content(item.key, &item.title)
                .w_full()
                .px(spacing::MEDIUM)
                .py(spacing::SMALL)
                .radius(radii::SMALL)
                .gap(spacing::MEDIUM)
                .fill(if is_selected {
                    color(dark::text::INTERACTIVE).alpha(0.2)
                } else {
                    rune::Color::TRANSPARENT
                })
                .border(0.0, rune::Color::TRANSPARENT)
                .child(icon(s, item.icon, layout::sidebar::ICON_SIZE).pixels_tint(icon_tint))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(item.title)
                                .font(rune::TextStyle {
                                    weight: 400.0,
                                    ..theme::BODY
                                })
                                .truncate(),
                        )
                        .child(caption(item.subtitle).truncate()),
                )
                .child(
                    caption("↩").color(color(if is_selected {
                        dark::text::SECONDARY
                    } else {
                        dark::stroke::MEDIUM
                    })),
                );
            if item.enabled {
                entry = entry.on_press_tx(move |s: &mut AppState, tx| {
                    execute(s, action.clone(), tx);
                });
            } else {
                entry = entry.disabled(true).focusable(false).opacity(0.45);
            }
            list = list.child(entry);
        }
    }

    col()
        .key("command-palette-modal")
        .role("dialog")
        .label("Command Palette")
        .w(620.0)
        .h(480.0)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(search_row)
        .child(list)
}
