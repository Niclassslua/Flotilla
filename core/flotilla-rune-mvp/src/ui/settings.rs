use super::*;
use flotilla_core::{
    agents::all_agent_descriptors,
    settings::{
        CoreCommitAttributionMode,
        CoreAppSettings, CoreAppearanceMode, CoreNotificationDelivery, CoreWorktreeOnSessionDelete,
    },
};
use std::{cell::Cell, path::Path};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Appearance,
    Sessions,
    Terminal,
    Git,
    Notifications,
    Agents,
    Companion,
}

/// Tab, key id, title, icon, and the macOS system tint of its icon tile.
const TABS: [(Tab, &str, &str, &str, u32); 8] = [
    (Tab::General, "general", "General", "settings", 0x8E8E93),
    (Tab::Appearance, "appearance", "Appearance", "palette", 0x0A84FF),
    (Tab::Sessions, "sessions", "Sessions", "layout-grid", 0x5E5CE6),
    (Tab::Terminal, "terminal", "Terminal", "terminal", 0x32ADE6),
    (Tab::Git, "git", "Git & Worktrees", "git-branch", 0xFF9F0A),
    (Tab::Notifications, "notifications", "Notifications", "bell", 0xFF453A),
    (Tab::Agents, "agents", "Agents", "cpu", 0xBF5AF2),
    (Tab::Companion, "companion", "iPhone Companion", "smartphone", 0x30D158),
];

pub(crate) struct SettingsState {
    pub values: CoreAppSettings,
    pub open: bool,
    tab: Tab,
    search: TextEdit,
    path: TextEdit,
    agent: AgentKind,
    executable: TextEdit,
    arguments: TextEdit,
    pub error: Option<String>,
    /// Delete Records is showing its confirmation, or the outcome of the last delete.
    confirm_attribution_delete: bool,
    attribution_note: Option<String>,
}

impl SettingsState {
    pub(crate) fn new(values: CoreAppSettings) -> Self {
        let mut state = Self {
            path: TextEdit::new(&values.worktree_base_directory),
            values,
            open: false,
            tab: Tab::General,
            search: TextEdit::new(""),
            agent: AgentKind::ClaudeCode,
            executable: TextEdit::new(""),
            arguments: TextEdit::new(""),
            error: None,
            confirm_attribution_delete: false,
            attribution_note: None,
        };
        state.select_agent(AgentKind::ClaudeCode);
        state
    }

    pub(crate) fn show(&mut self) {
        self.open = true;
        self.tab = Tab::General;
        self.search = TextEdit::new("");
        self.path = TextEdit::new(&self.values.worktree_base_directory);
        self.select_agent(self.agent);
    }

    fn select_agent(&mut self, agent: AgentKind) {
        self.agent = agent;
        let key = agent.case_name();
        self.executable = TextEdit::new(
            self.values
                .agent_overrides
                .paths
                .get(key)
                .map_or("", String::as_str),
        );
        self.arguments = TextEdit::new(
            self.values
                .agent_overrides
                .arguments
                .get(key)
                .map_or_else(String::new, |args| args.join("\n")),
        );
    }
}

pub(super) fn save(s: &mut AppState, change: impl FnOnce(&mut CoreAppSettings)) {
    if !s.ready || s.busy {
        return;
    }
    let mut next = s.settings.values.clone();
    change(&mut next);
    s.settings.error = None;
    if s.fixture {
        s.settings.values = next;
    } else {
        s.request(Request::SaveSettings(next));
    }
}

fn save_path(s: &mut AppState) {
    let directory = s.settings.path.text.trim().to_owned();
    if !Path::new(&directory).is_absolute() {
        s.settings.error = Some("Enter an absolute worktree directory.".into());
        return;
    }
    if Path::new(&directory).exists() && !Path::new(&directory).is_dir() {
        s.settings.error = Some("The worktree path points to a file.".into());
        return;
    }
    save(s, |settings| settings.worktree_base_directory = directory);
}

fn save_path_if_changed(s: &mut AppState) {
    if s.settings.path.text.trim() != s.settings.values.worktree_base_directory {
        save_path(s);
    }
}

fn save_agent(s: &mut AppState) {
    let key = s.settings.agent.case_name().to_owned();
    let executable = s.settings.executable.text.trim().to_owned();
    let args: Vec<_> = s
        .settings
        .arguments
        .text
        .lines()
        .filter(|arg| !arg.trim().is_empty())
        .map(str::to_owned)
        .collect();
    save(s, |settings| {
        if executable.is_empty() {
            settings.agent_overrides.paths.remove(&key);
        } else {
            settings
                .agent_overrides
                .paths
                .insert(key.clone(), executable);
        }
        if args.is_empty() {
            settings.agent_overrides.arguments.remove(&key);
        } else {
            settings.agent_overrides.arguments.insert(key, args);
        }
    });
}

fn save_agent_if_changed(s: &mut AppState) {
    let key = s.settings.agent.case_name();
    let executable = s.settings.executable.text.trim();
    let saved_exec = s
        .settings
        .values
        .agent_overrides
        .paths
        .get(key)
        .map(String::as_str)
        .unwrap_or("");
    let args: Vec<&str> = s
        .settings
        .arguments
        .text
        .lines()
        .filter(|arg| !arg.trim().is_empty())
        .collect();
    let saved_args: Vec<&str> = s
        .settings
        .values
        .agent_overrides
        .arguments
        .get(key)
        .map(|list| list.iter().map(String::as_str).collect())
        .unwrap_or_default();
    if executable != saved_exec || args != saved_args {
        save_agent(s);
    }
}

fn option(key: impl Into<String>, label: &str, selected: bool, busy: bool) -> El {
    button(key, label)
        .checked(selected)
        .disabled(busy)
        .fill(color(if selected {
            dark::stroke::MEDIUM
        } else {
            dark::surfaces::ELEVATED
        }))
}

/// Accent icon and title above a grouped card, like the Mac `SettingsSectionHeader`.
pub(super) fn section(s: &AppState, title: &str, glyph: &str, rows: Vec<El>) -> El {
    let accent = color(dark::accent::OCEAN);
    let mut card = col()
        .w_full()
        .radius(radii::MEDIUM)
        .fill(color(dark::surfaces::ELEVATED))
        .border(borders::HAIRLINE, color(dark::stroke::SUBTLE));
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            card = card.child(el().w_full().h(borders::HAIRLINE).fill(color(dark::stroke::SUBTLE)));
        }
        card = card.child(row);
    }
    col()
        .w_full()
        .gap(spacing::SMALL)
        .child(
            row()
                .center_y()
                .gap(spacing::SMALL)
                .px(spacing::SMALL)
                .child(icon(s, glyph, 14.0).pixels_tint(accent))
                .child(
                    text(title)
                        .font(rune::TextStyle::new(13.0, 600.0).family(theme::BODY.family))
                        .color(accent),
                ),
        )
        .child(card)
}

/// Label on the left, control on the right.
pub(super) fn form_row(label: &str, control: El) -> El {
    row()
        .w_full()
        .min_h(36.0)
        .center_y()
        .justify_between()
        .gap(spacing::MEDIUM)
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .child(text(label).font(rune::TextStyle::new(13.0, 400.0).family(theme::BODY.family)))
        .child(control)
}

/// Muted explanatory text inside a card.
pub(super) fn note(message: &str) -> El {
    caption(message)
        .w_full()
        .px(spacing::MEDIUM)
        .py(spacing::SMALL)
        .wrap()
}

/// Capsule switch with a sliding thumb.
pub(super) fn switch(key: &str, label: &str, value: bool, busy: bool) -> El {
    let thumb = el()
        .size(14.0, 14.0)
        .radius(7.0)
        .fill(rune::Color::WHITE);
    let track = row()
        .w(32.0)
        .h(18.0)
        .padding(2.0)
        .radius(9.0)
        .center_y()
        .fill(color(if value {
            dark::accent::OCEAN
        } else {
            dark::stroke::MEDIUM
        }));
    let track = if value {
        track.child(el().grow(1.0)).child(thumb)
    } else {
        track.child(thumb)
    };
    row()
        .key(key)
        .label(label)
        .role("checkbox")
        .focusable(true)
        .checked(value)
        .disabled(busy)
        .radius(9.0)
        .focus_border(color(dark::accent::OCEAN))
        .child(track)
}

fn setting_toggle(
    key: &str,
    label: &str,
    value: bool,
    busy: bool,
    change: impl Fn(&mut CoreAppSettings, bool) + 'static,
) -> El {
    form_row(
        label,
        switch(key, label, value, busy)
            .on_press(move |s: &mut AppState| save(s, |settings| change(settings, !value))),
    )
}

fn choose_button(key: &str) -> El {
    button_content(key, "Choose…")
        .fill(rune::Color::TRANSPARENT)
        .child(caption("Choose…").color(color(dark::accent::OCEAN)))
}

pub(super) fn view(s: &AppState) -> El {
    let state = &s.settings;
    let query = state.search.text.trim().to_lowercase();
    let mut tabs = col()
        .w(220.0)
        .h_full()
        .pr(spacing::MEDIUM)
        .border_sides([0.0, borders::HAIRLINE, 0.0, 0.0], color(dark::stroke::SUBTLE))
        .gap(spacing::SMALL)
        .child(
            field(&state.search, "settings-search", "Search settings")
                .single_line()
                .on_edit(|s: &mut AppState| &mut s.settings.search),
        );
    for (tab, id, label, glyph, tint) in TABS {
        if label.to_lowercase().contains(&query) {
            let selected = state.tab == tab;
            tabs = tabs.child(
                button_content(format!("settings.sidebar.{id}"), label)
                    .checked(selected)
                    .gap(spacing::SMALL)
                    .px(spacing::SMALL)
                    .py(5.0)
                    .fill(if selected {
                        color(dark::stroke::MEDIUM)
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .child(
                        el().size(22.0, 22.0)
                            .center()
                            .radius(5.0)
                            .fill(theme::color(tint))
                            .child(icon(s, glyph, 13.0).pixels_tint(rune::Color::WHITE)),
                    )
                    .child(text(label))
                    .on_press(move |s: &mut AppState| {
                        s.settings.tab = tab;
                        if tab == Tab::Companion {
                            super::companion::shown(s);
                        }
                    }),
            );
        }
    }
    if !TABS
        .iter()
        .any(|(_, _, label, _, _)| label.to_lowercase().contains(&query))
    {
        tabs = tabs.child(caption("No matching settings."));
    }
    tabs = tabs
        .child(el().grow(1.0))
        .child(caption(concat!("Flotilla ", env!("CARGO_PKG_VERSION"))).color(color(dark::text::MUTED)));

    let mut panel = col()
        .key("settings-modal")
        .label("Settings")
        .role("dialog")
        .w(800.0)
        .h(628.0)
        .padding(spacing::X_LARGE)
        .gap(spacing::LARGE)
        .fill(color(dark::surfaces::PANEL))
        .radius(radii::LARGE)
        .border(borders::THIN, color(dark::stroke::SUBTLE))
        .child(
            row()
                .center_y()
                .justify_between()
                .child(text("Settings").font(theme::LABEL))
                .child(button("settings-close", "Close").on_press_tx(AppState::dismiss_overlay)),
        )
        .child(
            row()
                .grow(1.0)
                .min_h(0.0)
                .gap(spacing::X_LARGE)
                .child(tabs)
                .child(
                    content(s)
                        .grow(1.0)
                        .min_w(0.0)
                        .min_h(0.0)
                        .scroll(rune::ScrollSpec::default()),
                ),
        );
    if let Some(error) = &state.error {
        panel = panel.child(text(error).color(color(dark::status::CRASHED)).wrap());
    }
    panel
}

fn content(s: &AppState) -> El {
    let state = &s.settings;
    let values = &state.values;
    let busy = s.busy || !s.ready;
    let page = col().gap(spacing::X_LARGE).pr(spacing::SMALL);
    match state.tab {
        Tab::Companion => super::companion::pane(s, page),
        Tab::General => page
            .child(section(
                s,
                "Worktrees",
                "layers",
                vec![
                    form_row(
                        "Base directory",
                        row()
                            .center_y()
                            .gap(spacing::SMALL)
                            .child(
                                field(
                                    &state.path,
                                    "Settings.WorktreeBaseDirectory",
                                    "Absolute directory path",
                                )
                                .w(260.0)
                                .single_line()
                                // Borderless and trailing-aligned like the Mac row; still editable.
                                .fill(rune::Color::TRANSPARENT)
                                .border(0.0, rune::Color::TRANSPARENT)
                                .align(rune::Align::End)
                                .on_edit(|s: &mut AppState| &mut s.settings.path)
                                .on_input_key(|s: &mut AppState, event, _| {
                                    if event.key != rune::Key::Enter {
                                        return false;
                                    }
                                    save_path(s);
                                    true
                                })
                                .on_focus_change(|s: &mut AppState, focused, _| {
                                    if !focused {
                                        save_path_if_changed(s);
                                    }
                                }),
                            )
                            .child(
                                choose_button("Settings.WorktreeBaseDirectoryChoose")
                                    .disabled(busy)
                                    .on_press_tx(|_: &mut AppState, tx| {
                                        tx.open_folder(
                                            rune::FileDialogOptions::default(),
                                            |s: &mut AppState, result, _| match result {
                                                Ok(Some(path)) => {
                                                    s.settings.path =
                                                        TextEdit::new(path.to_string_lossy());
                                                    save_path(s);
                                                }
                                                Err(error) => {
                                                    s.settings.error = Some(error.to_string())
                                                }
                                                Ok(None) => {}
                                            },
                                        );
                                    }),
                            ),
                    ),
                    note("New isolated checkouts are created here. Existing sessions are never moved. Sessions and their local terminal data stay on this computer."),
                ],
            ))
            // The Mac reopens it from Help; Linux has no menu bar.
            .child(section(
                s,
                "Welcome",
                "sparkles",
                vec![form_row(
                    "First-run tour",
                    button("settings-onboarding", "Welcome to Flotilla (Beta)…")
                        .disabled(busy)
                        .on_press_tx(|s: &mut AppState, tx| super::onboarding::reopen(s, tx)),
                )],
            ))
            .child(section(
                s,
                "Sidebar",
                "panel-left",
                vec![
                    setting_toggle(
                        "settings-rail-labels",
                        "Show labels on sidebar icons",
                        values.workspace.sidebar_rail_labels,
                        busy,
                        |settings, value| settings.workspace.sidebar_rail_labels = value,
                    ),
                    note("Labels appear under Home, Git, Issues, Files, Skills, and Rules on the tool rail, at the cost of a wider rail."),
                ],
            )),
        Tab::Appearance => {
            let mut options = segmented()
                .key("Settings.AppearancePicker")
                .label("Theme")
                .w(240.0);
            for (id, label, mode) in [
                ("system", "System", CoreAppearanceMode::System),
                ("light", "Light", CoreAppearanceMode::Light),
                ("dark", "Dark", CoreAppearanceMode::Dark),
            ] {
                options = options.child(
                    segment(format!("settings-theme-{id}"), label, values.appearance == mode)
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| {
                            save(s, |settings| settings.appearance = mode.clone())
                        }),
                );
            }
            page.child(section(
                s,
                "Appearance",
                "sun",
                vec![form_row("Appearance", options)],
            ))
        }
        Tab::Sessions => {
            let mut agents = row()
                .flex_wrap()
                .justify_end()
                .gap(spacing::X_SMALL)
                .max_w(320.0);
            let enabled = flotilla_core::onboarding::enabled_agents(&values.session_defaults);
            for descriptor in all_agent_descriptors().into_iter().filter(|d| enabled.contains(&d.kind)) {
                let key = descriptor.settings_key;
                agents = agents.child(
                    option(
                        format!("settings-default-{key}"),
                        &descriptor.display_name,
                        values.session_defaults.default_agent_raw_value == key,
                        busy || (!s.fixture && !s.agents.contains(&descriptor.kind)),
                    )
                    .on_press(move |s: &mut AppState| {
                        save(s, |settings| {
                            settings.session_defaults.default_agent_raw_value = key.clone()
                        })
                    }),
                );
            }
            page.child(section(
                s,
                "Defaults",
                "sliders-horizontal",
                vec![
                    form_row("Coding agent", agents),
                    note("New sessions open with this agent preselected."),
                    setting_toggle(
                        "settings-default-worktree",
                        "Create a worktree for project sessions",
                        values.session_defaults.create_worktree_by_default,
                        busy,
                        |settings, value| {
                            settings.session_defaults.create_worktree_by_default = value
                        },
                    ),
                ],
            ))
        }
        Tab::Terminal => page.child(section(
            s,
            "Terminal",
            "terminal",
            vec![form_row(
                "Font size",
                row()
                    .center_y()
                    .gap(spacing::SMALL)
                    .child(
                        button_content("settings-terminal-smaller", "Decrease")
                            .child(icon(s, "minus", 11.0))
                            .disabled(busy || values.terminal.font_size <= 9.0)
                            .on_press(|s: &mut AppState| {
                                save(s, |settings| {
                                    settings.terminal.font_size =
                                        (settings.terminal.font_size - 1.0).clamp(9.0, 28.0)
                                })
                            }),
                    )
                    .child(caption(format!("{} pt", values.terminal.font_size)).font(theme::MONO_CAPTION))
                    .child(
                        button_content("settings-terminal-larger", "Increase")
                            .child(icon(s, "plus", 11.0))
                            .disabled(busy || values.terminal.font_size >= 28.0)
                            .on_press(|s: &mut AppState| {
                                save(s, |settings| {
                                    settings.terminal.font_size =
                                        (settings.terminal.font_size + 1.0).clamp(9.0, 28.0)
                                })
                            }),
                    ),
            )],
        )),
        Tab::Git => {
            let mut actions = segmented()
                .key("Settings.WorktreeOnSessionDelete")
                .label("Worktree on session delete")
                .w(220.0);
            for (id, label, mode) in [
                ("keep", "Keep", CoreWorktreeOnSessionDelete::Keep),
                ("remove", "Remove", CoreWorktreeOnSessionDelete::Remove),
            ] {
                actions = actions.child(
                    segment(
                        format!("settings-worktree-{id}"),
                        label,
                        values.git.worktree_on_session_delete == mode,
                    )
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| {
                        save(s, |settings| {
                            settings.git.worktree_on_session_delete = mode.clone()
                        })
                    }),
                );
            }
            page.child(section(
                s,
                "Worktree Lifecycle",
                "git-branch",
                vec![
                    form_row("When deleting a session", actions),
                    note("Pre-selects Keep or Remove in the delete confirmation. You can still change it each time. The main checkout is never deleted."),
                    setting_toggle(
                        "settings-delete-branch",
                        "Delete branch when deleting its worktree",
                        values.git.delete_branch_with_worktree,
                        busy,
                        |settings, value| settings.git.delete_branch_with_worktree = value,
                    ),
                    note("Applies when the delete confirmation chooses Remove worktree."),
                ],
            ))
            .child(attribution_section(s, values, busy))
            .child(section(
                s,
                "GitHub Checks",
                "circle-check",
                vec![
                    setting_toggle(
                        "Settings.ShowCIBeforeSessionCommits",
                        "Show CI before a session's first commit",
                        values.git.show_ci_before_session_commits,
                        busy,
                        |settings, value| settings.git.show_ci_before_session_commits = value,
                    ),
                    note("Off, a session shows CI once it has committed, or when its branch has a pull request. On, a new worktree also shows the CI of the commit it started from, so a red main counts against it."),
                ],
            ))
            .child(section(
                s,
                "Worktree Creation",
                "circle-arrow-down",
                vec![
                    setting_toggle(
                        "settings-fetch-before-worktree",
                        "Fetch before creating a worktree",
                        values.git.fetch_before_creating_worktree,
                        busy,
                        |settings, value| settings.git.fetch_before_creating_worktree = value,
                    ),
                    note("Refreshes remote-tracking branches first, so a new worktree isn't cut from stale refs. Off by default to keep session launch fast; a failed fetch never blocks worktree creation."),
                ],
            ))
        }
        Tab::Notifications => {
            let prefs = &values.notifications;
            let mut delivery = segmented()
                .key("Settings.NotificationDeliveryPicker")
                .label("Show notifications")
                .w(300.0);
            for (id, label, mode) in [
                ("always", "Always", CoreNotificationDelivery::Always),
                (
                    "inactive",
                    "When Inactive",
                    CoreNotificationDelivery::OnlyWhenNotActive,
                ),
                ("never", "Never", CoreNotificationDelivery::Never),
            ] {
                delivery = delivery.child(
                    segment(format!("settings-notify-{id}"), label, prefs.delivery == mode)
                        .disabled(busy)
                        .on_press(move |s: &mut AppState| {
                            save(s, |settings| settings.notifications.delivery = mode.clone())
                        }),
                );
            }
            let off = busy || prefs.delivery == CoreNotificationDelivery::Never;
            page.child(section(
                s,
                "Session Events",
                "bell",
                vec![
                    form_row("Show notifications", delivery),
                    setting_toggle(
                        "settings-notify-waiting",
                        "Agent is waiting for input",
                        prefs.waiting_for_input_enabled,
                        off,
                        |settings, value| settings.notifications.waiting_for_input_enabled = value,
                    ),
                    setting_toggle(
                        "settings-notify-finished",
                        "Session finished",
                        prefs.finished_enabled,
                        off,
                        |settings, value| settings.notifications.finished_enabled = value,
                    ),
                    setting_toggle(
                        "settings-notify-ci",
                        "CI failed on a session's branch",
                        prefs.ci_failed_enabled,
                        off,
                        |settings, value| settings.notifications.ci_failed_enabled = value,
                    ),
                    note(if cfg!(target_os = "macos") {
                        "Notifications use the system notification center. They observe terminal output and process state and never approve agent prompts."
                    } else {
                        "Notifications are sent with notify-send and follow your desktop’s Do Not Disturb setting. They observe terminal output and process state and never approve agent prompts."
                    }),
                ],
            ))
        }
        Tab::Agents => {
            let mut agents = row().flex_wrap().gap(spacing::X_SMALL);
            let mut selected_name = String::new();
            for descriptor in all_agent_descriptors() {
                let agent = descriptor.kind;
                if state.agent == agent {
                    selected_name = descriptor.display_name.clone();
                }
                agents = agents.child(
                    option(
                        format!("settings-agent-{}", agent.case_name()),
                        &descriptor.display_name,
                        state.agent == agent,
                        busy,
                    )
                    .on_press(move |s: &mut AppState| s.settings.select_agent(agent)),
                );
            }
            page.child(section(
                s,
                "Your Agents",
                "users",
                vec![
                    row().w_full().px(spacing::MEDIUM).py(spacing::SMALL).child(agents),
                    note("Choose an agent to edit how Flotilla launches it."),
                ],
            ))
            .child(section(
                s,
                &selected_name,
                "cpu",
                vec![
                    form_row(
                        "Executable",
                        row()
                            .center_y()
                            .gap(spacing::SMALL)
                            .child(
                                field(
                                    &state.executable,
                                    "settings-agent-executable",
                                    "Default executable",
                                )
                                .w(260.0)
                                .single_line()
                                .on_edit(|s: &mut AppState| &mut s.settings.executable)
                                .on_input_key(|s: &mut AppState, event, _| {
                                    if event.key != rune::Key::Enter {
                                        return false;
                                    }
                                    save_agent(s);
                                    true
                                })
                                .on_focus_change(|s: &mut AppState, focused, _| {
                                    if !focused {
                                        save_agent_if_changed(s);
                                    }
                                }),
                            )
                            .child(
                                choose_button("settings-agent-executable-choose")
                                    .disabled(busy)
                                    .on_press_tx(|_: &mut AppState, tx| {
                                        tx.open_file(
                                            rune::FileDialogOptions::default(),
                                            |s: &mut AppState, result, _| match result {
                                                Ok(Some(path)) => {
                                                    s.settings.executable =
                                                        TextEdit::new(path.to_string_lossy());
                                                    save_agent(s);
                                                }
                                                Err(error) => {
                                                    s.settings.error = Some(error.to_string())
                                                }
                                                Ok(None) => {}
                                            },
                                        );
                                    }),
                            ),
                    ),
                    form_row(
                        "Arguments",
                        field(
                            &state.arguments,
                            "settings-agent-arguments",
                            "Additional arguments",
                        )
                        .w(260.0)
                        .h(78.0)
                        .on_edit(|s: &mut AppState| &mut s.settings.arguments)
                        .on_focus_change(|s: &mut AppState, focused, _| {
                            if !focused {
                                save_agent_if_changed(s);
                            }
                        }),
                    ),
                    note("Enter one argument per line. The session goal is delivered through the PTY after launch."),
                ],
            ))
            .children((state.agent == AgentKind::OpenCode).then(|| {
                let mut plans = segmented().key("settings-opencode-plan").label("OpenCode Plan").w(240.0);
                for (id, label, plan) in [
                    ("none", "None", flotilla_core::domain::OpenCodeSubscription::None),
                    ("zen", "Zen", flotilla_core::domain::OpenCodeSubscription::Zen),
                    ("go", "Go", flotilla_core::domain::OpenCodeSubscription::Go),
                ] {
                    plans = plans.child(
                        segment(format!("settings-opencode-plan-{id}"), label, values.open_code_subscription == plan)
                            .disabled(busy)
                            .on_press(move |s: &mut AppState| save(s, |settings| settings.open_code_subscription = plan)),
                    );
                }
                section(s, "OpenCode Plan", "network", vec![form_row("Plan", plans)])
            }))
            .child(section(s, "Supporting Tools", "wrench", {
                let mut rows = super::tools::status_rows(s);
                rows.push(
                    row().px(spacing::MEDIUM).py(spacing::SMALL).child(
                        button("settings-rescan-tools", "Rescan Tools").on_press(|s: &mut AppState| {
                            let dismissed = s.tools.dismissed;
                            s.tools = super::tools::Tools::scan();
                            s.tools.dismissed = dismissed;
                        }),
                    ),
                );
                rows.push(note("Flotilla checks your PATH and common local install locations. An explicit agent executable path takes priority."));
                rows
            }))
        }
    }
}

const THIS_COMPUTER: &str = if cfg!(target_os = "macos") { "On this Mac" } else { "On this computer" };

fn attribution_name(mode: &CoreCommitAttributionMode) -> &'static str {
    match mode {
        CoreCommitAttributionMode::Off => "Off",
        CoreCommitAttributionMode::Local => THIS_COMPUTER,
        CoreCommitAttributionMode::Shared => "Shared in the repository",
    }
}

/// Mac Settings › Git › Commit History, plus the per-project choice the Mac keeps in each
/// project card's menu (Rune has no native context menus on Linux).
fn attribution_section(s: &AppState, values: &CoreAppSettings, busy: bool) -> El {
    use CoreCommitAttributionMode::{Local, Off, Shared};
    let default = &values.git.default_commit_attribution;
    let mut modes = segmented().key("Settings.CommitAttribution").label("Commit attribution");
    for (id, mode) in [("off", Off), ("local", Local), ("shared", Shared)] {
        modes = modes.child(
            segment(format!("settings-attribution-{id}"), attribution_name(&mode), *default == mode)
                .disabled(busy)
                .on_press(move |s: &mut AppState| save(s, |settings| settings.git.default_commit_attribution = mode.clone())),
        );
    }
    let explanation = match default {
        Off => "Commits made in agent sessions aren't recorded. History still shows attribution recorded earlier.",
        Local => "Flotilla records the session, agent, model and prompt behind each commit in its database on this computer. Nothing is written into your repositories. Flotilla follows rewrites reported by Git and reconnects unique matching patches when possible.",
        Shared => "Agent commits using the attribution hook add an empty marker file under .flotilla/sessions, plus the session's prompt once, so attribution travels with the repository to every clone. The prompt stays in the repository's history.",
    };
    let mut rows = vec![
        setting_toggle(
            "Settings.HighlightUnseenCommits",
            "Highlight commits you haven't seen",
            values.git.highlight_unseen_commits,
            busy,
            |settings, value| settings.git.highlight_unseen_commits = value,
        ),
        note("Marks commits in a project's History that landed since you last opened it — useful when agents commit while you're away. The marker advances when you leave the History view."),
        form_row("Commit attribution", modes),
        note(&format!("{explanation} Each project can choose differently below.")),
    ];
    for project in &s.projects {
        let chosen = values.git.project_commit_attribution.get(&project.id);
        let mut choice = segmented().key(format!("settings-attribution-project-{}", project.id)).label(&project.name);
        for (id, mode) in [("default", None), ("off", Some(Off)), ("local", Some(Local)), ("shared", Some(Shared))] {
            let label = match &mode {
                None => "Default",
                Some(Off) => "Off",
                Some(Local) => "Local",
                Some(Shared) => "Shared",
            };
            let project_id = project.id.clone();
            choice = choice.child(
                segment(format!("settings-attribution-project-{}-{id}", project.id), label, chosen == mode.as_ref())
                    .disabled(busy)
                    .on_press(move |s: &mut AppState| {
                        let (project_id, mode) = (project_id.clone(), mode.clone());
                        save(s, move |settings| match mode {
                            Some(mode) => {
                                settings.git.project_commit_attribution.insert(project_id, mode);
                            }
                            None => {
                                settings.git.project_commit_attribution.remove(&project_id);
                            }
                        })
                    }),
            );
        }
        rows.push(form_row(&project.name, choice));
    }
    let state = &s.settings;
    rows.push(if state.confirm_attribution_delete {
        col()
            .w_full()
            .gap(spacing::SMALL)
            .px(spacing::MEDIUM)
            .py(spacing::SMALL)
            .child(text(&format!("Delete commit attribution recorded {}?", THIS_COMPUTER.to_lowercase())).font(rune::TextStyle::new(13.0, 600.0).family(theme::BODY.family)))
            .child(caption("History will no longer show which session, agent, model and prompt made the commits recorded here. Markers already committed to repositories are not affected.").wrap())
            .child(
                row()
                    .gap(spacing::SMALL)
                    .child(button("settings-attribution-delete-cancel", "Cancel").on_press(|s: &mut AppState| s.settings.confirm_attribution_delete = false))
                    .child(
                        button("settings-attribution-delete-confirm", "Delete Records")
                            .color(color(dark::status::CRASHED))
                            .on_press(|s: &mut AppState| {
                                s.settings.confirm_attribution_delete = false;
                                s.settings.attribution_note = Some(match s.delete_attribution_records() {
                                    Ok(()) => "Deleted the records kept on this computer.".into(),
                                    Err(error) => format!("Could not delete the records: {error}"),
                                });
                            }),
                    ),
            )
    } else {
        row()
            .w_full()
            .center_y()
            .gap(spacing::MEDIUM)
            .px(spacing::MEDIUM)
            .py(spacing::SMALL)
            .child(
                button("settings-attribution-delete", &format!("Delete Records {}…", if cfg!(target_os = "macos") { "on This Mac" } else { "on This Computer" }))
                    .disabled(s.fixture)
                    .on_press(|s: &mut AppState| {
                        s.settings.attribution_note = None;
                        s.settings.confirm_attribution_delete = true;
                    }),
            )
            .children(state.attribution_note.as_deref().map(caption))
    });
    section(s, "Commit History", "history", rows)
}

thread_local! {
    static LIGHT: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn apply_appearance(
    mode: &CoreAppearanceMode,
    system_dark: bool,
    fixture_override: Option<&CoreAppearanceMode>,
    fixture: bool,
) {
    let effective = if fixture {
        fixture_override.unwrap_or(&CoreAppearanceMode::Dark)
    } else {
        mode
    };
    LIGHT.set(match effective {
        CoreAppearanceMode::System => !system_dark,
        CoreAppearanceMode::Light => true,
        CoreAppearanceMode::Dark => false,
    });
}

pub(super) fn is_light() -> bool {
    LIGHT.get()
}

pub(super) fn color(rgb: u32) -> rune::Color {
    use theme::colors::light;
    let rgb = if LIGHT.get() {
        match rgb {
            // Terminal and canvas share the same token value in both palettes.
            dark::surfaces::CANVAS => light::surfaces::CANVAS,
            dark::surfaces::SIDEBAR => light::surfaces::SIDEBAR,
            dark::surfaces::PANEL => light::surfaces::PANEL,
            dark::surfaces::ELEVATED => light::surfaces::ELEVATED,
            dark::text::PRIMARY => light::text::PRIMARY,
            dark::text::SECONDARY => light::text::SECONDARY,
            dark::text::MUTED => light::text::MUTED,
            dark::text::INTERACTIVE => light::text::INTERACTIVE,
            dark::status::UNSTARTED => light::status::UNSTARTED,
            dark::status::CRASHED => light::status::CRASHED,
            dark::stroke::SUBTLE => light::stroke::SUBTLE,
            dark::stroke::MEDIUM => light::stroke::MEDIUM,
            _ => rgb,
        }
    } else {
        rgb
    };
    theme::color(rgb)
}
