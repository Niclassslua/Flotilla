//! Versioned application settings with per-field defaults and unknown-key preservation.

use crate::domain::OpenCodeSubscription;
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreAppearanceMode {
    System,
    Light,
    Dark,
}

impl CoreAppearanceMode {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
    fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

fn parse_subscription(s: &str) -> Option<OpenCodeSubscription> {
    match s {
        "none" => Some(OpenCodeSubscription::None),
        "zen" => Some(OpenCodeSubscription::Zen),
        "go" => Some(OpenCodeSubscription::Go),
        _ => None,
    }
}

fn subscription_str(s: OpenCodeSubscription) -> &'static str {
    match s {
        OpenCodeSubscription::None => "none",
        OpenCodeSubscription::Zen => "zen",
        OpenCodeSubscription::Go => "go",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreSessionNamingSource {
    AppleIntelligence,
    PromptDerived,
    AgentManaged,
}

impl CoreSessionNamingSource {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "appleIntelligence" => Some(Self::AppleIntelligence),
            "promptDerived" => Some(Self::PromptDerived),
            "agentManaged" => Some(Self::AgentManaged),
            _ => None,
        }
    }
    fn as_str(&self) -> &'static str {
        match self {
            Self::AppleIntelligence => "appleIntelligence",
            Self::PromptDerived => "promptDerived",
            Self::AgentManaged => "agentManaged",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreCommitAttributionMode {
    Off,
    Local,
    Shared,
}

impl CoreCommitAttributionMode {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "local" => Some(Self::Local),
            "shared" => Some(Self::Shared),
            _ => None,
        }
    }
    fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Local => "local",
            Self::Shared => "shared",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreWorktreeOnSessionDelete {
    Keep,
    Remove,
}

impl CoreWorktreeOnSessionDelete {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "keep" => Some(Self::Keep),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }
    fn as_str(&self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Remove => "remove",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum CoreNotificationDelivery {
    Never,
    OnlyWhenNotActive,
    Always,
}

impl CoreNotificationDelivery {
    fn from_str(s: &str) -> Self {
        match s {
            "never" => Self::Never,
            "onlyWhenNotActive" | "only_when_not_active" | "whenNotActive" => {
                Self::OnlyWhenNotActive
            }
            _ => Self::Always,
        }
    }
    fn as_str(&self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::OnlyWhenNotActive => "onlyWhenNotActive",
            Self::Always => "always",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreAgentOverrides {
    pub paths: std::collections::HashMap<String, String>,
    pub arguments: std::collections::HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreSessionDefaults {
    pub create_worktree_by_default: bool,
    pub default_agent_raw_value: String,
    pub naming_source: CoreSessionNamingSource,
    pub enabled_agent_raw_values: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreTerminalPreferences {
    pub font_size: f64,
    pub option_acts_as_meta: bool,
    pub scroll_speed: f64,
    pub gpu_rendering: bool,
    pub editor_font_size: f64,
    pub background_opacity: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreNotificationPreferences {
    pub delivery: CoreNotificationDelivery,
    pub waiting_for_input_enabled: bool,
    pub finished_enabled: bool,
    pub ci_failed_enabled: bool,
    pub dock_badge_enabled: bool,
    pub menu_bar_extra_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreGitPreferences {
    pub delete_branch_with_worktree: bool,
    pub worktree_on_session_delete: CoreWorktreeOnSessionDelete,
    pub fetch_before_creating_worktree: bool,
    pub highlight_unseen_commits: bool,
    pub default_commit_attribution: CoreCommitAttributionMode,
    pub project_commit_attribution: std::collections::HashMap<String, CoreCommitAttributionMode>,
    pub show_ci_before_session_commits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreHomeWidgetConfig {
    pub project_id: Option<String>,
    pub time_window_days: Option<i64>,
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreHomeWidgetEntry {
    pub id: String,
    pub kind: String,
    pub size: String,
    pub config: CoreHomeWidgetConfig,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreWorkspacePreferences {
    pub grid_column_count: i64,
    pub grid_row_count: i64,
    pub grid_selected_session_ids: Vec<String>,
    pub grid_dim_enabled: bool,
    pub grid_dim_intensity: f64,
    pub sidebar_rail_labels: bool,
    pub session_group: String,
    pub home_widgets: Option<Vec<CoreHomeWidgetEntry>>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct CoreAppSettings {
    pub agent_overrides: CoreAgentOverrides,
    pub open_code_subscription: OpenCodeSubscription,
    pub worktree_base_directory: String,
    pub appearance: CoreAppearanceMode,
    pub liquid_glass_enabled: bool,
    pub accent_color: String,
    pub workspace: CoreWorkspacePreferences,
    pub session_defaults: CoreSessionDefaults,
    pub terminal: CoreTerminalPreferences,
    pub notifications: CoreNotificationPreferences,
    pub git: CoreGitPreferences,
    pub onboarding_version: i64,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DecodeSettingsResult {
    pub settings: CoreAppSettings,
    pub decoded_ok: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Error))]
pub enum SettingsError {
    UnreadableExistingPayload,
    IoFailed { message: String },
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnreadableExistingPayload => write!(
                f,
                "Existing settings payload could not be decoded and was preserved."
            ),
            Self::IoFailed { message } => write!(f, "Settings I/O failed: {message}"),
        }
    }
}

impl CoreAppSettings {
    pub fn default_with_worktree_dir(default_worktree_dir: &str) -> Self {
        Self {
            agent_overrides: CoreAgentOverrides {
                paths: Default::default(),
                arguments: Default::default(),
            },
            open_code_subscription: OpenCodeSubscription::None,
            worktree_base_directory: default_worktree_dir.to_string(),
            appearance: CoreAppearanceMode::System,
            liquid_glass_enabled: false,
            accent_color: "original".into(),
            workspace: CoreWorkspacePreferences {
                grid_column_count: 3,
                grid_row_count: 2,
                grid_selected_session_ids: vec![],
                grid_dim_enabled: false,
                grid_dim_intensity: 0.4,
                sidebar_rail_labels: false,
                session_group: "all".into(),
                home_widgets: None,
            },
            session_defaults: CoreSessionDefaults {
                create_worktree_by_default: true,
                default_agent_raw_value: "claudeCode".into(),
                naming_source: CoreSessionNamingSource::AppleIntelligence,
                enabled_agent_raw_values: None,
            },
            terminal: CoreTerminalPreferences {
                font_size: 14.0,
                option_acts_as_meta: true,
                scroll_speed: 1.0,
                gpu_rendering: false,
                editor_font_size: 13.0,
                background_opacity: 0.42,
            },
            notifications: CoreNotificationPreferences {
                delivery: CoreNotificationDelivery::Always,
                waiting_for_input_enabled: true,
                finished_enabled: true,
                ci_failed_enabled: true,
                dock_badge_enabled: true,
                menu_bar_extra_enabled: true,
            },
            git: CoreGitPreferences {
                delete_branch_with_worktree: true,
                worktree_on_session_delete: CoreWorktreeOnSessionDelete::Keep,
                fetch_before_creating_worktree: false,
                highlight_unseen_commits: true,
                default_commit_attribution: CoreCommitAttributionMode::Local,
                project_commit_attribution: Default::default(),
                show_ci_before_session_commits: false,
            },
            onboarding_version: 0,
        }
    }
}

fn s_opt(obj: &Map<String, Value>, k: &str) -> Option<String> {
    obj.get(k).and_then(Value::as_str).map(str::to_string)
}
fn b_or(obj: &Map<String, Value>, k: &str, def: bool) -> bool {
    obj.get(k).and_then(Value::as_bool).unwrap_or(def)
}
fn i_or(obj: &Map<String, Value>, k: &str, def: i64) -> i64 {
    obj.get(k).and_then(Value::as_i64).unwrap_or(def)
}
fn f_or(obj: &Map<String, Value>, k: &str, def: f64) -> f64 {
    obj.get(k).and_then(Value::as_f64).unwrap_or(def)
}
fn obj<'a>(map: &'a Map<String, Value>, k: &str) -> Option<&'a Map<String, Value>> {
    map.get(k).and_then(Value::as_object)
}
fn str_vec_opt(obj: &Map<String, Value>, k: &str) -> Option<Vec<String>> {
    obj.get(k)
        .and_then(Value::as_array)
        .and_then(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect())
}

pub fn decode_settings_bytes(
    raw: Option<&[u8]>,
    default_worktree_dir: &str,
) -> DecodeSettingsResult {
    let mut out = CoreAppSettings::default_with_worktree_dir(default_worktree_dir);
    let Some(bytes) = raw else {
        return DecodeSettingsResult {
            settings: out,
            decoded_ok: true,
        };
    };
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(bytes) else {
        return DecodeSettingsResult {
            settings: out,
            decoded_ok: false,
        };
    };

    if let Some(ov) = obj(&root, "agentOverrides") {
        if let Some(paths) = obj(ov, "paths") {
            for (k, v) in paths {
                if let Some(s) = v.as_str() {
                    out.agent_overrides.paths.insert(k.clone(), s.into());
                }
            }
        }
        if let Some(args) = obj(ov, "arguments") {
            for (k, v) in args {
                if let Some(arr) = v.as_array().and_then(|a| {
                    a.iter()
                        .map(|e| e.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                }) {
                    out.agent_overrides.arguments.insert(k.clone(), arr);
                }
            }
        }
    } else {
        if let Some(lp) = obj(&root, "agentPaths") {
            for (old, kind) in [
                ("claudeCodePath", "claudeCode"),
                ("codexCLIPath", "codexCLI"),
                ("openCodePath", "openCode"),
                ("antigravityPath", "antigravity"),
                ("cursorAgentPath", "cursorAgent"),
            ] {
                if let Some(p) = s_opt(lp, old).filter(|s| !s.is_empty()) {
                    out.agent_overrides.paths.insert(kind.into(), p);
                }
            }
        }
        if let Some(la) = obj(&root, "agentArguments") {
            for (old, kind) in [
                ("claudeCodeArguments", "claudeCode"),
                ("codexCLIArguments", "codexCLI"),
                ("openCodeArguments", "openCode"),
                ("antigravityArguments", "antigravity"),
                ("cursorAgentArguments", "cursorAgent"),
            ] {
                if let Some(arr) = str_vec_opt(la, old).filter(|v| !v.is_empty()) {
                    out.agent_overrides.arguments.insert(kind.into(), arr);
                }
            }
        }
    }

    if let Some(s) = s_opt(&root, "openCodeSubscription").and_then(|v| parse_subscription(&v)) {
        out.open_code_subscription = s;
    }
    if let Some(s) = s_opt(&root, "worktreeBaseDirectory") {
        out.worktree_base_directory = s;
    }
    if let Some(s) = s_opt(&root, "appearance").and_then(|v| CoreAppearanceMode::from_str(&v)) {
        out.appearance = s;
    }
    out.liquid_glass_enabled = b_or(&root, "liquidGlassEnabled", out.liquid_glass_enabled);
    if let Some(s) = s_opt(&root, "accentColor") {
        out.accent_color = s;
    }
    out.onboarding_version = i_or(&root, "onboardingVersion", 0);

    if let Some(t) = obj(&root, "terminal") {
        out.terminal.font_size = f_or(t, "fontSize", 14.0);
        out.terminal.option_acts_as_meta = b_or(t, "optionActsAsMeta", true);
        out.terminal.scroll_speed = f_or(t, "scrollSpeed", 1.0);
        out.terminal.gpu_rendering = b_or(t, "gpuRendering", false);
        out.terminal.editor_font_size = f_or(t, "editorFontSize", 13.0);
        out.terminal.background_opacity = f_or(t, "backgroundOpacity", 0.42);
    }

    if let Some(n) = obj(&root, "notifications") {
        out.notifications.delivery = s_opt(n, "delivery")
            .map(|s| CoreNotificationDelivery::from_str(&s))
            .unwrap_or(CoreNotificationDelivery::Always);
        out.notifications.waiting_for_input_enabled = b_or(n, "waitingForInputEnabled", true);
        out.notifications.finished_enabled = b_or(n, "finishedEnabled", true);
        out.notifications.ci_failed_enabled = b_or(n, "ciFailedEnabled", true);
        out.notifications.dock_badge_enabled = b_or(n, "dockBadgeEnabled", true);
        out.notifications.menu_bar_extra_enabled = b_or(n, "menuBarExtraEnabled", true);
    }

    let mut session_had_explicit_naming = false;
    if let Some(sd) = obj(&root, "sessionDefaults") {
        out.session_defaults.create_worktree_by_default = b_or(sd, "createWorktreeByDefault", true);
        if let Some(ns) =
            s_opt(sd, "namingSource").and_then(|s| CoreSessionNamingSource::from_str(&s))
        {
            out.session_defaults.naming_source = ns;
            session_had_explicit_naming = true;
        } else if let Some(ts) =
            s_opt(sd, "titleNamingSource").and_then(|s| CoreSessionNamingSource::from_str(&s))
        {
            out.session_defaults.naming_source = ts;
            session_had_explicit_naming = true;
        } else if let Some(b) = sd.get("agentManagedTitleEnabled").and_then(Value::as_bool) {
            out.session_defaults.naming_source = if b {
                CoreSessionNamingSource::AgentManaged
            } else {
                CoreSessionNamingSource::PromptDerived
            };
            session_had_explicit_naming = true;
        } else {
            out.session_defaults.naming_source = CoreSessionNamingSource::AgentManaged;
        }
        out.session_defaults.default_agent_raw_value = match sd.get("defaultAgentRawValue") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => match n.as_i64() {
                Some(0) => "claudeCode",
                Some(1) => "codexCLI",
                Some(2) => "openCode",
                Some(3) => "antigravity",
                _ => "claudeCode",
            }
            .into(),
            _ => "claudeCode".into(),
        };
        out.session_defaults.enabled_agent_raw_values = str_vec_opt(sd, "enabledAgentRawValues");
    }

    if let Some(g) = obj(&root, "git") {
        out.git.delete_branch_with_worktree = b_or(g, "deleteBranchWithWorktree", true);
        out.git.worktree_on_session_delete = s_opt(g, "worktreeOnSessionDelete")
            .and_then(|s| CoreWorktreeOnSessionDelete::from_str(&s))
            .unwrap_or(CoreWorktreeOnSessionDelete::Keep);
        out.git.fetch_before_creating_worktree = b_or(g, "fetchBeforeCreatingWorktree", false);
        out.git.highlight_unseen_commits = b_or(g, "highlightUnseenCommits", true);
        out.git.default_commit_attribution = s_opt(g, "defaultCommitAttribution")
            .and_then(|s| CoreCommitAttributionMode::from_str(&s))
            .unwrap_or_else(|| {
                if b_or(g, "stampAgentTrailer", true) {
                    CoreCommitAttributionMode::Local
                } else {
                    CoreCommitAttributionMode::Off
                }
            });
        if let Some(proj) = obj(g, "projectCommitAttribution") {
            for (k, v) in proj {
                if let Some(mode) = v.as_str().and_then(CoreCommitAttributionMode::from_str) {
                    out.git.project_commit_attribution.insert(k.clone(), mode);
                }
            }
        }
        out.git.show_ci_before_session_commits = b_or(g, "showCIBeforeSessionCommits", false);
        if !session_had_explicit_naming {
            if let Some(wt) =
                s_opt(g, "worktreeNamingSource").and_then(|s| CoreSessionNamingSource::from_str(&s))
            {
                out.session_defaults.naming_source = wt;
            }
        }
    }

    if let Some(w) = obj(&root, "workspace") {
        out.workspace.grid_column_count = i_or(w, "gridColumnCount", 3);
        out.workspace.grid_row_count = i_or(w, "gridRowCount", 2);
        out.workspace.grid_selected_session_ids =
            str_vec_opt(w, "gridSelectedSessionIDs").unwrap_or_default();
        out.workspace.grid_dim_enabled = b_or(w, "gridDimEnabled", false);
        out.workspace.grid_dim_intensity = f_or(w, "gridDimIntensity", 0.4);
        out.workspace.sidebar_rail_labels = b_or(w, "sidebarRailLabels", false);
        if let Some(sg) = s_opt(w, "sessionGroup") {
            out.workspace.session_group = sg;
        }
        if let Some(arr) = w.get("homeWidgets").and_then(Value::as_array) {
            let parsed: Option<Vec<CoreHomeWidgetEntry>> = arr
                .iter()
                .map(|item| {
                    let m = item.as_object()?;
                    let cfg = obj(m, "config")
                        .map(|c| CoreHomeWidgetConfig {
                            project_id: s_opt(c, "projectID"),
                            time_window_days: c.get("timeWindowDays").and_then(Value::as_i64),
                            agent: s_opt(c, "agent"),
                        })
                        .unwrap_or(CoreHomeWidgetConfig {
                            project_id: None,
                            time_window_days: None,
                            agent: None,
                        });
                    Some(CoreHomeWidgetEntry {
                        id: s_opt(m, "id")?,
                        kind: s_opt(m, "kind")?,
                        size: s_opt(m, "size")?,
                        config: cfg,
                    })
                })
                .collect();
            out.workspace.home_widgets = parsed;
        }
    }

    DecodeSettingsResult {
        settings: out,
        decoded_ok: true,
    }
}

fn ensure_obj<'a>(map: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    if !map.get(key).is_some_and(Value::is_object) {
        map.insert(key.into(), Value::Object(Map::new()));
    }
    match map.get_mut(key) {
        Some(Value::Object(m)) => m,
        _ => unreachable!(),
    }
}

pub fn encode_settings_bytes(
    settings: &CoreAppSettings,
    existing_raw: Option<&[u8]>,
) -> Result<Vec<u8>, SettingsError> {
    let mut root = match existing_raw {
        None => Map::new(),
        Some(bytes) => match serde_json::from_slice::<Value>(bytes) {
            Ok(Value::Object(m)) => m,
            _ => return Err(SettingsError::UnreadableExistingPayload),
        },
    };

    {
        let ov = ensure_obj(&mut root, "agentOverrides");
        let paths: Map<String, Value> = settings
            .agent_overrides
            .paths
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        let args: Map<String, Value> = settings
            .agent_overrides
            .arguments
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    Value::Array(v.iter().cloned().map(Value::String).collect()),
                )
            })
            .collect();
        ov.insert("paths".into(), Value::Object(paths));
        ov.insert("arguments".into(), Value::Object(args));
    }
    root.insert(
        "openCodeSubscription".into(),
        Value::String(subscription_str(settings.open_code_subscription).into()),
    );
    root.insert(
        "worktreeBaseDirectory".into(),
        Value::String(settings.worktree_base_directory.clone()),
    );
    root.insert(
        "appearance".into(),
        Value::String(settings.appearance.as_str().into()),
    );
    root.insert(
        "liquidGlassEnabled".into(),
        Value::Bool(settings.liquid_glass_enabled),
    );
    root.insert(
        "accentColor".into(),
        Value::String(settings.accent_color.clone()),
    );
    root.insert(
        "onboardingVersion".into(),
        Value::Number(settings.onboarding_version.into()),
    );

    {
        let w = ensure_obj(&mut root, "workspace");
        w.insert(
            "gridColumnCount".into(),
            Value::Number(settings.workspace.grid_column_count.into()),
        );
        w.insert(
            "gridRowCount".into(),
            Value::Number(settings.workspace.grid_row_count.into()),
        );
        w.insert(
            "gridSelectedSessionIDs".into(),
            Value::Array(
                settings
                    .workspace
                    .grid_selected_session_ids
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
        w.insert(
            "gridDimEnabled".into(),
            Value::Bool(settings.workspace.grid_dim_enabled),
        );
        w.insert(
            "gridDimIntensity".into(),
            serde_json::json!(settings.workspace.grid_dim_intensity),
        );
        w.insert(
            "sidebarRailLabels".into(),
            Value::Bool(settings.workspace.sidebar_rail_labels),
        );
        w.insert(
            "sessionGroup".into(),
            Value::String(settings.workspace.session_group.clone()),
        );
        match &settings.workspace.home_widgets {
            Some(list) => {
                let arr = list.iter().map(|e| {
                    let mut cfg = Map::new();
                    if let Some(p) = &e.config.project_id { cfg.insert("projectID".into(), Value::String(p.clone())); }
                    if let Some(d) = e.config.time_window_days { cfg.insert("timeWindowDays".into(), Value::Number(d.into())); }
                    if let Some(a) = &e.config.agent { cfg.insert("agent".into(), Value::String(a.clone())); }
                    serde_json::json!({ "id": e.id, "kind": e.kind, "size": e.size, "config": Value::Object(cfg) })
                }).collect();
                w.insert("homeWidgets".into(), Value::Array(arr));
            }
            None => {
                w.remove("homeWidgets");
            }
        }
    }
    {
        let sd = ensure_obj(&mut root, "sessionDefaults");
        sd.insert(
            "createWorktreeByDefault".into(),
            Value::Bool(settings.session_defaults.create_worktree_by_default),
        );
        sd.insert(
            "defaultAgentRawValue".into(),
            Value::String(settings.session_defaults.default_agent_raw_value.clone()),
        );
        sd.insert(
            "namingSource".into(),
            Value::String(settings.session_defaults.naming_source.as_str().into()),
        );
        match &settings.session_defaults.enabled_agent_raw_values {
            Some(vals) => {
                sd.insert(
                    "enabledAgentRawValues".into(),
                    Value::Array(vals.iter().cloned().map(Value::String).collect()),
                );
            }
            None => {
                sd.remove("enabledAgentRawValues");
            }
        }
    }
    {
        let t = ensure_obj(&mut root, "terminal");
        t.insert(
            "fontSize".into(),
            serde_json::json!(settings.terminal.font_size),
        );
        t.insert(
            "optionActsAsMeta".into(),
            Value::Bool(settings.terminal.option_acts_as_meta),
        );
        t.insert(
            "scrollSpeed".into(),
            serde_json::json!(settings.terminal.scroll_speed),
        );
        t.insert(
            "gpuRendering".into(),
            Value::Bool(settings.terminal.gpu_rendering),
        );
        t.insert(
            "editorFontSize".into(),
            serde_json::json!(settings.terminal.editor_font_size),
        );
        t.insert(
            "backgroundOpacity".into(),
            serde_json::json!(settings.terminal.background_opacity),
        );
    }
    {
        let n = ensure_obj(&mut root, "notifications");
        n.insert(
            "delivery".into(),
            Value::String(settings.notifications.delivery.as_str().into()),
        );
        n.insert(
            "waitingForInputEnabled".into(),
            Value::Bool(settings.notifications.waiting_for_input_enabled),
        );
        n.insert(
            "finishedEnabled".into(),
            Value::Bool(settings.notifications.finished_enabled),
        );
        n.insert(
            "ciFailedEnabled".into(),
            Value::Bool(settings.notifications.ci_failed_enabled),
        );
        n.insert(
            "dockBadgeEnabled".into(),
            Value::Bool(settings.notifications.dock_badge_enabled),
        );
        n.insert(
            "menuBarExtraEnabled".into(),
            Value::Bool(settings.notifications.menu_bar_extra_enabled),
        );
    }
    {
        let g = ensure_obj(&mut root, "git");
        g.insert(
            "deleteBranchWithWorktree".into(),
            Value::Bool(settings.git.delete_branch_with_worktree),
        );
        g.insert(
            "worktreeOnSessionDelete".into(),
            Value::String(settings.git.worktree_on_session_delete.as_str().into()),
        );
        g.insert(
            "fetchBeforeCreatingWorktree".into(),
            Value::Bool(settings.git.fetch_before_creating_worktree),
        );
        g.insert(
            "highlightUnseenCommits".into(),
            Value::Bool(settings.git.highlight_unseen_commits),
        );
        g.insert(
            "defaultCommitAttribution".into(),
            Value::String(settings.git.default_commit_attribution.as_str().into()),
        );
        let proj: Map<String, Value> = settings
            .git
            .project_commit_attribution
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.as_str().into())))
            .collect();
        g.insert("projectCommitAttribution".into(), Value::Object(proj));
        g.insert(
            "showCIBeforeSessionCommits".into(),
            Value::Bool(settings.git.show_ci_before_session_commits),
        );
    }

    serde_json::to_vec(&Value::Object(root)).map_err(|e| SettingsError::IoFailed {
        message: e.to_string(),
    })
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn decode_settings_json(
    raw: Option<Vec<u8>>,
    default_worktree_base_dir: String,
) -> DecodeSettingsResult {
    decode_settings_bytes(raw.as_deref(), &default_worktree_base_dir)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn encode_settings_json(
    settings: CoreAppSettings,
    existing_raw: Option<Vec<u8>>,
) -> Result<Vec<u8>, SettingsError> {
    encode_settings_bytes(&settings, existing_raw.as_deref())
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn load_settings_file(path: String, default_worktree_base_dir: String) -> DecodeSettingsResult {
    match std::fs::read(Path::new(&path)) {
        Ok(raw) => decode_settings_bytes(Some(&raw), &default_worktree_base_dir),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            decode_settings_bytes(None, &default_worktree_base_dir)
        }
        Err(_) => DecodeSettingsResult {
            settings: CoreAppSettings::default_with_worktree_dir(&default_worktree_base_dir),
            decoded_ok: false,
        },
    }
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn save_settings_file(path: String, settings: CoreAppSettings) -> Result<(), SettingsError> {
    let p = Path::new(&path);
    let existing = match std::fs::read(p) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(SettingsError::IoFailed {
                message: error.to_string(),
            });
        }
    };
    let encoded = encode_settings_bytes(&settings, existing.as_deref())?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| SettingsError::IoFailed {
            message: e.to_string(),
        })?;
    }
    let tmp = p.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, &encoded).map_err(|e| SettingsError::IoFailed {
        message: e.to_string(),
    })?;
    std::fs::rename(&tmp, p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        SettingsError::IoFailed {
            message: e.to_string(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn b18_unknown_enum_preserves_valid_fields_and_unknown_keys_and_corrupt_is_never_overwritten() {
        let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../FlotillaUnitTests/SessionFixtures/settings-fixtures.json");
        let fixture: Value =
            serde_json::from_slice(&std::fs::read(&fixture_path).unwrap()).unwrap();
        let unknown_enum_json = fixture["unknownEnumValuePayloadJSON"]
            .as_str()
            .unwrap()
            .as_bytes();

        let decoded = decode_settings_bytes(Some(unknown_enum_json), "/tmp/default-wt");
        assert!(decoded.decoded_ok);
        // Appearance had an unknown future enum -> falls back to System, while all other fields survive!
        assert_eq!(decoded.settings.appearance, CoreAppearanceMode::System);
        assert_eq!(
            decoded.settings.worktree_base_directory,
            "/Users/dev/custom-worktrees"
        );
        assert_eq!(decoded.settings.terminal.font_size, 18.0);
        assert!(!decoded.settings.git.delete_branch_with_worktree);

        // Saving merged settings preserves unknown keys like `futureUnknownFlag`.
        let reencoded = encode_settings_bytes(&decoded.settings, Some(unknown_enum_json)).unwrap();
        let reencoded_val: Value = serde_json::from_slice(&reencoded).unwrap();
        assert_eq!(reencoded_val["futureUnknownFlag"], Value::Bool(true));
        assert_eq!(
            reencoded_val["worktreeBaseDirectory"],
            Value::String("/Users/dev/custom-worktrees".into())
        );

        // Completely undecodable payload returns decoded_ok=false and refuses overwrite on save.
        let bad_bytes = b"{not valid json at all";
        let failed = decode_settings_bytes(Some(bad_bytes), "/tmp/default-wt");
        assert!(!failed.decoded_ok);
        assert_eq!(failed.settings.worktree_base_directory, "/tmp/default-wt");
        assert_eq!(
            encode_settings_bytes(&failed.settings, Some(bad_bytes)),
            Err(SettingsError::UnreadableExistingPayload)
        );
    }

    #[test]
    fn settings_file_round_trip_and_legacy_migrations() {
        let dir =
            std::env::temp_dir().join(format!("flotilla-settings-test-{}", uuid::Uuid::new_v4()));
        let file = dir.join("settings.json");

        let mut s = CoreAppSettings::default_with_worktree_dir("/tmp/wt");
        s.appearance = CoreAppearanceMode::Dark;
        s.terminal.font_size = 16.5;
        save_settings_file(file.to_string_lossy().into(), s.clone()).unwrap();
        let loaded = load_settings_file(file.to_string_lossy().into(), "/tmp/fallback".into());
        assert!(loaded.decoded_ok);
        assert_eq!(loaded.settings, s);
        let _ = std::fs::remove_dir_all(&dir);

        let legacy = br#"{"worktreeBaseDirectory":"/tmp/worktrees","sessionDefaults":{"createWorktreeByDefault":false},"git":{"worktreeNamingSource":"promptDerived"}}"#;
        let res = decode_settings_bytes(Some(legacy), "/tmp/fallback");
        assert_eq!(
            res.settings.session_defaults.naming_source,
            CoreSessionNamingSource::PromptDerived
        );
        assert!(!res.settings.session_defaults.create_worktree_by_default);
    }
}
