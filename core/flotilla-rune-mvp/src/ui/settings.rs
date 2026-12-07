use super::*;
use flotilla_core::{
    agents::all_agent_descriptors,
    settings::{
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
}

const TABS: [(Tab, &str, &str); 7] = [
    (Tab::General, "general", "General"),
    (Tab::Appearance, "appearance", "Appearance"),
    (Tab::Sessions, "sessions", "Sessions"),
    (Tab::Terminal, "terminal", "Terminal"),
    (Tab::Git, "git", "Git & Worktrees"),
    (Tab::Notifications, "notifications", "Notifications"),
    (Tab::Agents, "agents", "Agents"),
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

fn save(s: &mut AppState, change: impl FnOnce(&mut CoreAppSettings)) {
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

fn group(label: &str) -> El {
    col()
        .gap(spacing::SMALL)
        .child(text(label).font(theme::LABEL))
}

fn setting_toggle(
    key: &str,
    label: &str,
    value: bool,
    busy: bool,
    change: impl Fn(&mut CoreAppSettings, bool) + 'static,
) -> El {
    row()
        .center_y()
        .justify_between()
        .gap(spacing::SMALL)
        .child(text(label))
        .child(
            option(key, if value { "On" } else { "Off" }, value, busy)
                .label(label)
                .role("checkbox")
                .on_press(move |s: &mut AppState| save(s, |settings| change(settings, !value))),
        )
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
    for (tab, id, label) in TABS {
        if label.to_lowercase().contains(&query) {
            tabs = tabs.child(
                option(
                    format!("settings.sidebar.{id}"),
                    label,
                    state.tab == tab,
                    false,
                )
                .on_press(move |s: &mut AppState| s.settings.tab = tab),
            );
        }
    }
    if !TABS
        .iter()
        .any(|(_, _, label)| label.to_lowercase().contains(&query))
    {
        tabs = tabs.child(caption("No matching settings."));
    }
    tabs = tabs
        .child(el().grow(1.0))
        .child(caption("Flotilla · Beta").color(color(dark::text::MUTED)));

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
    let section = col().gap(spacing::LARGE);
    match state.tab {
        Tab::General => section
            .child(
                group("Worktree base directory").child(
                    field(
                        &state.path,
                        "Settings.WorktreeBaseDirectory",
                        "Absolute directory path",
                    )
                    .single_line()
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
                ),
            )
            .child(setting_toggle(
                "settings-rail-labels",
                "Show labels in the project tool rail",
                values.workspace.sidebar_rail_labels,
                busy,
                |settings, value| settings.workspace.sidebar_rail_labels = value,
            )),
        Tab::Appearance => {
            let mut options = row()
                .key("Settings.AppearancePicker")
                .label("Theme")
                .gap(spacing::SMALL);
            for (id, label, mode) in [
                ("system", "System", CoreAppearanceMode::System),
                ("dark", "Dark", CoreAppearanceMode::Dark),
                ("light", "Light", CoreAppearanceMode::Light),
            ] {
                options = options.child(
                    option(
                        format!("settings-theme-{id}"),
                        label,
                        values.appearance == mode,
                        busy,
                    )
                    .on_press(move |s: &mut AppState| {
                        save(s, |settings| settings.appearance = mode.clone())
                    }),
                );
            }
            section.child(group("Theme").child(options))
        }
        Tab::Sessions => {
            let mut agents = group("Default coding agent");
            for descriptor in all_agent_descriptors() {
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
            section.child(agents).child(setting_toggle(
                "settings-default-worktree",
                "Create worktrees by default",
                values.session_defaults.create_worktree_by_default,
                busy,
                |settings, value| settings.session_defaults.create_worktree_by_default = value,
            ))
        }
        Tab::Terminal => section.child(
            group("Font size").child(
                row()
                    .center_y()
                    .gap(spacing::SMALL)
                    .child(
                        button("settings-terminal-smaller", "Decrease")
                            .disabled(busy || values.terminal.font_size <= 9.0)
                            .on_press(|s: &mut AppState| {
                                save(s, |settings| {
                                    settings.terminal.font_size =
                                        (settings.terminal.font_size - 1.0).clamp(9.0, 28.0)
                                })
                            }),
                    )
                    .child(text(format!("{} px", values.terminal.font_size)))
                    .child(
                        button("settings-terminal-larger", "Increase")
                            .disabled(busy || values.terminal.font_size >= 28.0)
                            .on_press(|s: &mut AppState| {
                                save(s, |settings| {
                                    settings.terminal.font_size =
                                        (settings.terminal.font_size + 1.0).clamp(9.0, 28.0)
                                })
                            }),
                    ),
            ),
        ),
        Tab::Git => {
            let mut actions = row()
                .key("Settings.WorktreeOnSessionDelete")
                .label("Worktree on session delete")
                .gap(spacing::SMALL);
            for (id, label, mode) in [
                ("keep", "Keep worktree", CoreWorktreeOnSessionDelete::Keep),
                (
                    "remove",
                    "Delete worktree",
                    CoreWorktreeOnSessionDelete::Remove,
                ),
            ] {
                actions = actions.child(
                    option(
                        format!("settings-worktree-{id}"),
                        label,
                        values.git.worktree_on_session_delete == mode,
                        busy,
                    )
                    .on_press(move |s: &mut AppState| {
                        save(s, |settings| {
                            settings.git.worktree_on_session_delete = mode.clone()
                        })
                    }),
                );
            }
            section
                .child(group("When deleting a session").child(actions))
                .child(setting_toggle(
                    "settings-delete-branch",
                    "Delete branch with worktree",
                    values.git.delete_branch_with_worktree,
                    busy,
                    |settings, value| settings.git.delete_branch_with_worktree = value,
                ))
                .child(setting_toggle(
                    "settings-fetch-before-worktree",
                    "Fetch before creating a worktree",
                    values.git.fetch_before_creating_worktree,
                    busy,
                    |settings, value| settings.git.fetch_before_creating_worktree = value,
                ))
        }
        Tab::Notifications => {
            let prefs = &values.notifications;
            let mut delivery = row()
                .key("Settings.NotificationDeliveryPicker")
                .label("Show notifications")
                .gap(spacing::SMALL);
            for (id, label, mode) in [
                ("always", "Always", CoreNotificationDelivery::Always),
                (
                    "inactive",
                    "When Flotilla isn’t focused",
                    CoreNotificationDelivery::OnlyWhenNotActive,
                ),
                ("never", "Never", CoreNotificationDelivery::Never),
            ] {
                delivery = delivery.child(
                    option(
                        format!("settings-notify-{id}"),
                        label,
                        prefs.delivery == mode,
                        busy,
                    )
                    .on_press(move |s: &mut AppState| {
                        save(s, |settings| settings.notifications.delivery = mode.clone())
                    }),
                );
            }
            let off = busy || prefs.delivery == CoreNotificationDelivery::Never;
            section
                .child(group("Show notifications").child(delivery))
                .child(setting_toggle(
                    "settings-notify-waiting",
                    "Agent is waiting for input",
                    prefs.waiting_for_input_enabled,
                    off,
                    |settings, value| settings.notifications.waiting_for_input_enabled = value,
                ))
                .child(setting_toggle(
                    "settings-notify-finished",
                    "Session finished",
                    prefs.finished_enabled,
                    off,
                    |settings, value| settings.notifications.finished_enabled = value,
                ))
                .child(setting_toggle(
                    "settings-notify-ci",
                    "CI failed on a session's branch",
                    prefs.ci_failed_enabled,
                    off,
                    |settings, value| settings.notifications.ci_failed_enabled = value,
                ))
                .child(
                    caption(if cfg!(target_os = "macos") {
                        "Notifications use the system notification center. They never approve agent prompts."
                    } else {
                        "Notifications are sent with notify-send and follow your desktop’s Do Not Disturb setting. They never approve agent prompts."
                    })
                    .wrap(),
                )
        }
        Tab::Agents => {
            let mut agents = col().gap(spacing::X_SMALL);
            for descriptor in all_agent_descriptors() {
                let agent = descriptor.kind;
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
            section
                .child(agents)
                .child(
                    group("Executable").child(
                        field(
                            &state.executable,
                            "settings-agent-executable",
                            "Default executable",
                        )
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
                    ),
                )
                .child(
                    group("Arguments (one per line)").child(
                        field(
                            &state.arguments,
                            "settings-agent-arguments",
                            "Additional arguments",
                        )
                        .h(78.0)
                        .on_edit(|s: &mut AppState| &mut s.settings.arguments)
                        .on_focus_change(|s: &mut AppState, focused, _| {
                            if !focused {
                                save_agent_if_changed(s);
                            }
                        }),
                    ),
                )
        }
    }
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
