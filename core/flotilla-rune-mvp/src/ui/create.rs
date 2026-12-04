use super::*;
use flotilla_core::{agents::agent_descriptor, domain::SessionMode};

pub(super) fn view(s: &AppState) -> El {
    let descriptor = agent_descriptor(s.draft.agent);
    let mut agents = row().gap(spacing::X_SMALL).w_full();
    for agent in [
        AgentKind::ClaudeCode,
        AgentKind::CodexCli,
        AgentKind::OpenCode,
        AgentKind::Antigravity,
    ] {
        let enabled = s.agents.contains(&agent);
        let mut tile = button_content(format!("agent-{}", agent.case_name()), agent.display_name())
            .grow(1.0)
            .padding(spacing::SMALL)
            .border(
                borders::THIN,
                color(if s.draft.agent == agent {
                    dark::accent::OCEAN
                } else {
                    dark::stroke::SUBTLE
                }),
            )
            .child(logo(s, agent, layout::sidebar::ICON_SIZE))
            .child(caption(agent.display_name()));
        if enabled {
            tile = tile.on_press(move |s: &mut AppState| {
                s.draft.select_agent(agent);
                s.picker = None;
            });
        } else {
            tile = tile.disabled(true).focusable(false).opacity(0.5);
        }
        agents = agents.child(tile);
    }
    let models = std::iter::once(("Default".to_owned(), None)).chain(
        descriptor
            .fallback_models
            .iter()
            .map(|name| (name.clone(), Some(name.clone()))),
    );
    let efforts = std::iter::once(("Default".to_owned(), None)).chain(
        descriptor
            .effort_levels
            .iter()
            .copied()
            .map(|level| (descriptor.effort_label(level), Some(level))),
    );
    let mut choices = row().gap(spacing::MEDIUM).child(picker(
        s,
        "model",
        "Model",
        s.draft.model.as_deref().unwrap_or("Default"),
        models,
        |s, value| s.draft.model = value,
    ));
    if descriptor.supports_effort() {
        let effort = s
            .draft
            .effort
            .map(|level| descriptor.effort_label(level))
            .unwrap_or_else(|| "Default".into());
        choices = choices.child(picker(
            s,
            "effort",
            "Effort",
            &effort,
            efforts,
            |s, value| s.draft.effort = value,
        ));
    }
    let project = s
        .projects
        .iter()
        .find(|project| Some(&project.id) == s.draft.project_id.as_ref());
    let mut workspace = col().w_full().gap(spacing::X_SMALL).child(
        field(&s.directory, "directory", "Working directory")
            .single_line()
            .on_edit(|s: &mut AppState| {
                if s.draft.project_id.is_some() {
                    s.draft.select_project(None);
                }
                &mut s.directory
            }),
    );
    if !s.projects.is_empty() {
        let projects = std::iter::once(("Directory".to_owned(), None)).chain(
            s.projects
                .iter()
                .map(|project| (project.name.clone(), Some(project.id.clone()))),
        );
        workspace = workspace.child(picker(
            s,
            "project",
            "Workspace",
            project.map_or("Directory", |project| &project.name),
            projects,
            |s, id| {
                let project = s
                    .projects
                    .iter()
                    .find(|project| Some(&project.id) == id.as_ref() && id.is_some());
                s.draft.select_project(project);
                if let Some(project) = project {
                    s.directory = TextEdit::new(&project.root_path);
                }
            },
        ));
    }
    workspace = workspace.child(
        row()
            .gap(spacing::X_SMALL)
            .child(
                choice("main-checkout", "Main Checkout", !s.draft.new_worktree)
                    .on_press(|s: &mut AppState| s.draft.new_worktree = false),
            )
            .child(
                choice("new-worktree", "New Worktree", s.draft.new_worktree)
                    .on_press(|s: &mut AppState| s.draft.new_worktree = true),
            ),
    );
    let mode = row()
        .gap(spacing::X_SMALL)
        .child(
            choice("mode-act", "Act", s.draft.mode == SessionMode::Act)
                .on_press(|s: &mut AppState| s.draft.mode = SessionMode::Act),
        )
        .child(
            choice("mode-plan", "Plan", s.draft.mode == SessionMode::Plan)
                .on_press(|s: &mut AppState| s.draft.mode = SessionMode::Plan),
        );
    let mut fields = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(layout::modal::FIELD_SPACING)
        .scroll(rune::ScrollSpec::default())
        .child(
            field(&s.goal, "goal", "Goal")
                .h(layout::terminal::MIN_HEIGHT / 2.0)
                .on_edit(|s: &mut AppState| &mut s.goal),
        )
        .child(agents)
        .child(choices)
        .child(workspace)
        .child(mode);
    if let Some(message) = &s.message {
        fields = fields.child(caption(message).wrap());
    }
    col()
        .key("create-session-modal")
        .role("dialog")
        .label("New Session")
        .w(layout::modal::WIDTH)
        .h(layout::modal::MAX_HEIGHT)
        .padding(spacing::X_LARGE)
        .gap(layout::modal::FIELD_SPACING)
        .fill(color(dark::surfaces::ELEVATED))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(text("New Session").font(theme::LABEL))
        .child(fields)
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(spacing::MEDIUM)
                .child(
                    button("cancel-create-session", "Cancel")
                        .disabled(s.busy)
                        .on_press(|s: &mut AppState| {
                            if !s.busy {
                                s.creating = false;
                                s.picker = None;
                            }
                        }),
                )
                .child(
                    choice("create-session", "Launch", true)
                        .disabled(s.busy)
                        .on_press(|s: &mut AppState| s.create()),
                ),
        )
}

fn choice(key: &str, label: &str, selected: bool) -> El {
    button(key, label).border(
        borders::THIN,
        color(if selected {
            dark::accent::OCEAN
        } else {
            dark::stroke::SUBTLE
        }),
    )
}

fn picker<T: Clone + 'static>(
    s: &AppState,
    key: &'static str,
    label: &str,
    current: &str,
    options: impl IntoIterator<Item = (String, T)>,
    choose: fn(&mut AppState, T),
) -> El {
    let mut picker = col().gap(spacing::X_SMALL).child(
        button(format!("{key}-picker"), &format!("{label} · {current}")).on_press(
            move |s: &mut AppState| {
                s.picker = if s.picker == Some(key) {
                    None
                } else {
                    Some(key)
                }
            },
        ),
    );
    if s.picker == Some(key) {
        let mut menu = col()
            .max_h(layout::terminal::MIN_HEIGHT / 2.0)
            .scroll(rune::ScrollSpec::default())
            .gap(spacing::X_SMALL);
        for (index, (name, value)) in options.into_iter().enumerate() {
            menu = menu.child(button(format!("{key}-option-{index}"), &name).on_press(
                move |s: &mut AppState| {
                    choose(s, value.clone());
                    s.picker = None;
                },
            ));
        }
        picker = picker.child(menu);
    }
    picker
}
