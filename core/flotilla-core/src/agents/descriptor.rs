//! Per-agent descriptor table.
//!
//! This is the single `match` on `AgentKind` in `agents/`: every agent-specific
//! flag, effort set, resume strategy, and quirk lives here alongside a link to
//! `docs/providers/`.

use crate::domain::{AgentEffort, AgentKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum FlagStyle {
    SeparateTokens,
    JoinedWithEquals,
    BareValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FlagSpec {
    pub token: String,
    pub style: FlagStyle,
}

impl FlagSpec {
    pub fn arguments(&self, value: &str) -> Vec<String> {
        match self.style {
            FlagStyle::SeparateTokens => {
                if self.token.is_empty() {
                    vec![value.to_string()]
                } else {
                    vec![self.token.clone(), value.to_string()]
                }
            }
            FlagStyle::JoinedWithEquals => {
                if self.token.is_empty() {
                    vec![value.to_string()]
                } else {
                    vec![format!("{}={value}", self.token)]
                }
            }
            FlagStyle::BareValue => vec![value.to_string()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ArgumentPlacement {
    AppendFlags,
    LeadingSubcommand { subcommand: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum AgentResumeStrategy {
    Assignable {
        assign: FlagSpec,
        resume: FlagSpec,
        placement: ArgumentPlacement,
    },
    Discoverable {
        resume: FlagSpec,
        placement: ArgumentPlacement,
    },
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum EffortFlagStyle {
    Flag { spec: FlagSpec },
    ConfigAssignment { flag: String, key: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EffortFlagSpec {
    pub style: EffortFlagStyle,
}

impl EffortFlagSpec {
    pub fn arguments(&self, effort: AgentEffort) -> Vec<String> {
        let raw = effort_raw_value(effort);
        match &self.style {
            EffortFlagStyle::Flag { spec } => spec.arguments(raw),
            EffortFlagStyle::ConfigAssignment { flag, key } => {
                vec![flag.clone(), format!("{key}=\"{raw}\"")]
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum HostInstructionsStyle {
    None,
    AppendSystemPromptFlag,
    CodexDeveloperInstructions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ModelCatalogFormat {
    ClaudeInitialize,
    CodexDebugModels,
    OpenCodeModels,
    AntigravityModels,
    CursorListModels,
    PiListModels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SessionDiscoveryFormat {
    ClaudeJsonl,
    CodexSqliteAndIndex,
    OpenCodeCliAndDb,
    AntigravityTranscriptAndDb,
    CursorMetaJson,
    /// Pi's own extension reports the conversation; nothing is discovered from disk.
    PiExtension,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EffortLabelEntry {
    pub effort: AgentEffort,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AgentDescriptor {
    pub kind: AgentKind,
    pub display_name: String,
    pub binary_name: String,
    pub settings_key: String,
    pub model_flag: Option<FlagSpec>,
    pub effort_flag: Option<EffortFlagSpec>,
    /// `None`: the goal can't go on argv and is typed into the terminal instead.
    pub prompt_flag: Option<FlagSpec>,
    pub plan_mode_flags: Vec<String>,
    pub plan_via_initial_input: bool,
    pub always_flags: Vec<String>,
    pub name_flag: Option<String>,
    pub host_instructions_style: HostInstructionsStyle,
    pub model_catalog_format: ModelCatalogFormat,
    pub session_discovery_format: SessionDiscoveryFormat,
    pub effort_levels: Vec<AgentEffort>,
    pub effort_labels: Vec<EffortLabelEntry>,
    pub fallback_models: Vec<String>,
    pub multiline_newline: Vec<u8>,
    pub resume: AgentResumeStrategy,
    /// The CLI restores a conversation's own model and effort, so a resume passes neither.
    pub resume_restores_model: bool,
    pub accessibility_id_prefix: String,
}

pub fn effort_raw_value(effort: AgentEffort) -> &'static str {
    match effort {
        AgentEffort::Off => "off",
        AgentEffort::Minimal => "minimal",
        AgentEffort::Low => "low",
        AgentEffort::Medium => "medium",
        AgentEffort::High => "high",
        AgentEffort::Xhigh => "xhigh",
        AgentEffort::Max => "max",
        AgentEffort::Ultra => "ultra",
    }
}

pub fn default_effort_display_name(effort: AgentEffort) -> &'static str {
    match effort {
        AgentEffort::Off => "Off",
        AgentEffort::Minimal => "Minimal",
        AgentEffort::Low => "Low",
        AgentEffort::Medium => "Medium",
        AgentEffort::High => "High",
        AgentEffort::Xhigh => "X-High",
        AgentEffort::Max => "Max",
        AgentEffort::Ultra => "Ultra",
    }
}

impl AgentDescriptor {
    pub fn supports_plan_mode(&self) -> bool {
        !self.plan_mode_flags.is_empty() || self.plan_via_initial_input
    }

    pub fn supports_effort(&self) -> bool {
        !self.effort_levels.is_empty()
    }

    pub fn effort_label(&self, level: AgentEffort) -> String {
        self.effort_labels
            .iter()
            .find(|entry| entry.effort == level)
            .map(|entry| entry.label.clone())
            .unwrap_or_else(|| default_effort_display_name(level).to_string())
    }

    pub fn invocation_hint(&self, level: AgentEffort) -> Option<String> {
        if !self.effort_levels.contains(&level) {
            return None;
        }
        let raw = effort_raw_value(level);
        match &self.effort_flag.as_ref()?.style {
            EffortFlagStyle::Flag { spec } => Some(format!("{} {} {raw}", self.binary_name, spec.token)),
            EffortFlagStyle::ConfigAssignment { flag, key } => {
                let short_flag = if flag == "--config" { "-c" } else { flag.as_str() };
                Some(format!("{} {short_flag} {key}=\"{raw}\"", self.binary_name))
            }
        }
    }
}

/// Whether the agent has a Plan mode Flotilla can start it in.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn agent_supports_plan_mode(agent: AgentKind) -> bool {
    agent_descriptor(agent).supports_plan_mode()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn all_agent_descriptors() -> Vec<AgentDescriptor> {
    vec![
        agent_descriptor(AgentKind::ClaudeCode),
        agent_descriptor(AgentKind::CodexCli),
        agent_descriptor(AgentKind::OpenCode),
        agent_descriptor(AgentKind::Antigravity),
        agent_descriptor(AgentKind::CursorAgent),
        agent_descriptor(AgentKind::Pi),
    ]
}

/// The single `match` on `AgentKind` in `agents/`.
/// Each entry documents its quirks with a link to `docs/providers/`.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn agent_descriptor(kind: AgentKind) -> AgentDescriptor {
    match kind {
        // See docs/providers/claude-code.md
        AgentKind::ClaudeCode => AgentDescriptor {
            kind,
            display_name: "Claude Code".into(),
            binary_name: "claude".into(),
            settings_key: "claudeCode".into(),
            model_flag: Some(FlagSpec { token: "--model".into(), style: FlagStyle::SeparateTokens }),
            effort_flag: Some(EffortFlagSpec {
                style: EffortFlagStyle::Flag {
                    spec: FlagSpec { token: "--effort".into(), style: FlagStyle::SeparateTokens },
                },
            }),
            prompt_flag: Some(FlagSpec { token: "".into(), style: FlagStyle::BareValue }),
            plan_mode_flags: vec!["--permission-mode".into(), "plan".into()],
            plan_via_initial_input: false,
            always_flags: vec![],
            name_flag: Some("--name".into()),
            host_instructions_style: HostInstructionsStyle::AppendSystemPromptFlag,
            model_catalog_format: ModelCatalogFormat::ClaudeInitialize,
            session_discovery_format: SessionDiscoveryFormat::ClaudeJsonl,
            effort_levels: vec![
                AgentEffort::Low,
                AgentEffort::Medium,
                AgentEffort::High,
                AgentEffort::Xhigh,
                AgentEffort::Max,
            ],
            effort_labels: vec![],
            fallback_models: vec![
                "sonnet".into(),
                "opus".into(),
                "haiku".into(),
                "fable".into(),
                "best".into(),
                "opusplan".into(),
            ],
            multiline_newline: vec![0x1B, 0x0D],
            resume: AgentResumeStrategy::Assignable {
                assign: FlagSpec { token: "--session-id".into(), style: FlagStyle::SeparateTokens },
                resume: FlagSpec { token: "--resume".into(), style: FlagStyle::SeparateTokens },
                placement: ArgumentPlacement::AppendFlags,
            },
            resume_restores_model: false,
            accessibility_id_prefix: "Settings.ClaudeCode".into(),
        },

        // See docs/providers/codex-cli.md
        AgentKind::CodexCli => AgentDescriptor {
            kind,
            display_name: "Codex CLI".into(),
            binary_name: "codex".into(),
            settings_key: "codexCLI".into(),
            model_flag: Some(FlagSpec { token: "--model".into(), style: FlagStyle::SeparateTokens }),
            effort_flag: Some(EffortFlagSpec {
                style: EffortFlagStyle::ConfigAssignment {
                    flag: "--config".into(),
                    key: "model_reasoning_effort".into(),
                },
            }),
            prompt_flag: Some(FlagSpec { token: "".into(), style: FlagStyle::BareValue }),
            plan_mode_flags: vec![],
            plan_via_initial_input: true,
            always_flags: vec![],
            name_flag: None,
            host_instructions_style: HostInstructionsStyle::CodexDeveloperInstructions,
            model_catalog_format: ModelCatalogFormat::CodexDebugModels,
            session_discovery_format: SessionDiscoveryFormat::CodexSqliteAndIndex,
            effort_levels: vec![
                AgentEffort::Minimal,
                AgentEffort::Low,
                AgentEffort::Medium,
                AgentEffort::High,
                AgentEffort::Xhigh,
                AgentEffort::Max,
                AgentEffort::Ultra,
            ],
            effort_labels: vec![EffortLabelEntry {
                effort: AgentEffort::Xhigh,
                label: "Extra High".into(),
            }],
            fallback_models: vec![
                "gpt-5.6-sol".into(),
                "gpt-5.6-terra".into(),
                "gpt-5.6-luna".into(),
                "gpt-5.5".into(),
                "gpt-5.4".into(),
                "gpt-5.4-mini".into(),
            ],
            multiline_newline: vec![0x0A],
            resume: AgentResumeStrategy::Discoverable {
                resume: FlagSpec { token: "".into(), style: FlagStyle::BareValue },
                placement: ArgumentPlacement::LeadingSubcommand { subcommand: "resume".into() },
            },
            resume_restores_model: false,
            accessibility_id_prefix: "Settings.CodexCLI".into(),
        },

        // See docs/providers/opencode.md
        AgentKind::OpenCode => AgentDescriptor {
            kind,
            display_name: "OpenCode".into(),
            binary_name: "opencode".into(),
            settings_key: "openCode".into(),
            model_flag: Some(FlagSpec { token: "--model".into(), style: FlagStyle::SeparateTokens }),
            effort_flag: None,
            prompt_flag: Some(FlagSpec { token: "--prompt".into(), style: FlagStyle::SeparateTokens }),
            plan_mode_flags: vec!["--agent".into(), "plan".into()],
            plan_via_initial_input: false,
            always_flags: vec![],
            name_flag: None,
            host_instructions_style: HostInstructionsStyle::None,
            model_catalog_format: ModelCatalogFormat::OpenCodeModels,
            session_discovery_format: SessionDiscoveryFormat::OpenCodeCliAndDb,
            effort_levels: vec![],
            effort_labels: vec![],
            fallback_models: vec![
                "opencode/nemotron-3-ultra-free",
                "opencode/nemotron-3.5-lightning-free",
                "opencode/big-pickle",
                "opencode/deepseek-v4-flash-free",
                "opencode/hy3-free",
                "opencode/laguna-s-2.1-free",
                "opencode/mimo-v2.5-free",
                "opencode-go/deepseek-v4-flash",
                "opencode-go/deepseek-v4-pro",
                "opencode-go/glm-5.1",
                "opencode-go/glm-5.2",
                "opencode-go/glm-5.3",
                "opencode-go/gpt-5.6-luna",
                "opencode-go/grok-4.5",
                "opencode-go/hy3",
                "opencode-go/kimi-k2.6",
                "opencode-go/kimi-k2.7-code",
                "opencode-go/kimi-k3",
                "opencode-go/mimo-v2.5",
                "opencode-go/mimo-v2.5-pro",
                "opencode-go/minimax-m2.7",
                "opencode-go/minimax-m3",
                "opencode-go/qwen3.6-plus",
                "opencode-go/qwen3.7-max",
                "opencode-go/qwen3.7-plus",
                "opencode-go/qwen3.8-max",
                "openrouter/~anthropic/claude-sonnet-latest",
                "openrouter/~anthropic/claude-opus-latest",
                "openrouter/~anthropic/claude-haiku-latest",
                "openrouter/~openai/gpt-latest",
                "openrouter/~openai/gpt-mini-latest",
                "openrouter/~x-ai/grok-latest",
                "openrouter/~deepseek/deepseek-v4-flash-latest",
                "openrouter/~moonshotai/kimi-latest",
                "openrouter/anthropic/claude-3.5-sonnet",
                "openrouter/anthropic/claude-3.5-haiku",
                "openrouter/anthropic/claude-3-opus",
                "openrouter/openai/gpt-4o",
                "openrouter/openai/gpt-4o-mini",
                "openrouter/openai/o1",
                "openrouter/openai/o3-mini",
                "openrouter/x-ai/grok-4.5",
                "openrouter/meta-llama/llama-3.3-70b-instruct",
                "openrouter/mistralai/mistral-large",
                "openrouter/deepseek/deepseek-chat",
                "openrouter/deepseek/deepseek-r1",
                "openrouter/qwen/qwen-2.5-coder-32b-instruct",
                "openrouter/qwen/qwen3-coder",
                "openrouter/nvidia/nemotron-3-ultra-550b-a55b",
                "openrouter/anthropic/claude-opus-4",
                "openrouter/anthropic/claude-sonnet-4",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            multiline_newline: vec![0x0A],
            resume: AgentResumeStrategy::Discoverable {
                resume: FlagSpec { token: "--session".into(), style: FlagStyle::SeparateTokens },
                placement: ArgumentPlacement::AppendFlags,
            },
            resume_restores_model: false,
            accessibility_id_prefix: "Settings.OpenCode".into(),
        },

        // See docs/providers/antigravity.md
        // Effort is baked into the model slug (`gemini-3.7-flash-high`), so
        // `effort_flag` is None while `effort_levels` stays non-empty.
        AgentKind::Antigravity => AgentDescriptor {
            kind,
            display_name: "Antigravity".into(),
            binary_name: "agy".into(),
            settings_key: "antigravity".into(),
            model_flag: Some(FlagSpec { token: "--model".into(), style: FlagStyle::SeparateTokens }),
            effort_flag: None,
            prompt_flag: Some(FlagSpec {
                token: "--prompt-interactive".into(),
                style: FlagStyle::SeparateTokens,
            }),
            plan_mode_flags: vec!["--mode".into(), "plan".into()],
            plan_via_initial_input: false,
            always_flags: vec![],
            name_flag: None,
            host_instructions_style: HostInstructionsStyle::None,
            model_catalog_format: ModelCatalogFormat::AntigravityModels,
            session_discovery_format: SessionDiscoveryFormat::AntigravityTranscriptAndDb,
            effort_levels: vec![AgentEffort::Low, AgentEffort::Medium, AgentEffort::High],
            effort_labels: vec![],
            fallback_models: vec![
                "gemini-3.7-flash-high",
                "gemini-3.7-flash-medium",
                "gemini-3.7-flash-low",
                "gemini-3.6-flash-high",
                "gemini-3.6-flash-medium",
                "gemini-3.6-flash-low",
                "gemini-3.5-flash-high",
                "gemini-3.5-flash-medium",
                "gemini-3.5-flash-low",
                "gemini-3.1-pro-high",
                "gemini-3.1-pro-low",
                "claude-sonnet-4-6",
                "claude-opus-4-6-thinking",
                "gpt-oss-120b-medium",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            multiline_newline: vec![0x0A],
            resume: AgentResumeStrategy::Discoverable {
                resume: FlagSpec { token: "--conversation".into(), style: FlagStyle::SeparateTokens },
                placement: ArgumentPlacement::AppendFlags,
            },
            resume_restores_model: false,
            accessibility_id_prefix: "Settings.Antigravity".into(),
        },

        // See docs/providers/cursor-agent.md
        // Effort is baked into the model slug (`grok-4.7-high`).
        // `--trust` avoids blocking on an interactive trust dialog inside the pane.
        AgentKind::CursorAgent => AgentDescriptor {
            kind,
            display_name: "Cursor Agent".into(),
            binary_name: "agent".into(),
            settings_key: "cursorAgent".into(),
            model_flag: Some(FlagSpec { token: "--model".into(), style: FlagStyle::SeparateTokens }),
            effort_flag: None,
            prompt_flag: Some(FlagSpec { token: "".into(), style: FlagStyle::BareValue }),
            plan_mode_flags: vec!["--plan".into()],
            plan_via_initial_input: false,
            always_flags: vec!["--trust".into()],
            name_flag: None,
            host_instructions_style: HostInstructionsStyle::None,
            model_catalog_format: ModelCatalogFormat::CursorListModels,
            session_discovery_format: SessionDiscoveryFormat::CursorMetaJson,
            effort_levels: vec![
                AgentEffort::Minimal,
                AgentEffort::Low,
                AgentEffort::Medium,
                AgentEffort::High,
                AgentEffort::Xhigh,
                AgentEffort::Max,
            ],
            effort_labels: vec![EffortLabelEntry {
                effort: AgentEffort::Xhigh,
                label: "Extra High".into(),
            }],
            fallback_models: vec![
                "auto",
                "grok-4.7-medium",
                "cursor-grok-4.6-medium",
                "composer-2.5",
                "claude-opus-5-5-medium",
                "claude-opus-5-medium",
                "claude-opus-4-8-medium",
                "gpt-5.6-sol-medium",
                "gpt-5.5-medium",
                "claude-fable-5-1-medium",
                "claude-fable-5-medium",
                "cursor-grok-4.5-medium",
                "gemini-3.8-flash-medium",
                "gemini-3.7-flash-medium",
                "muse-spark-1.3-medium",
                "gpt-5.6-terra-medium",
                "claude-sonnet-5-medium",
                "claude-4.6-sonnet-medium",
                "gpt-5.3-codex",
                "claude-opus-4-7-medium",
                "gpt-5.4-medium",
                "claude-4.6-opus-high",
                "claude-4.5-opus-high",
                "gpt-5.2",
                "gpt-5.6-luna-medium",
                "gemini-3.6-flash-medium",
                "gemini-3.1-pro",
                "gpt-5.4-mini-medium",
                "gpt-5.4-nano-medium",
                "claude-4.5-sonnet",
                "gpt-5.1",
                "gemini-3-flash",
                "gemini-3.5-flash",
                "claude-4-sonnet",
                "gpt-5-mini",
                "kimi-k3-high",
                "kimi-k2.7-code",
                "glm-5.2-high",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            multiline_newline: vec![0x0A],
            resume: AgentResumeStrategy::Assignable {
                assign: FlagSpec { token: "--resume".into(), style: FlagStyle::SeparateTokens },
                resume: FlagSpec { token: "--resume".into(), style: FlagStyle::SeparateTokens },
                placement: ArgumentPlacement::AppendFlags,
            },
            resume_restores_model: false,
            accessibility_id_prefix: "Settings.CursorAgent".into(),
        },

        // See docs/providers/pi.md
        // `--session-id` creates a conversation when the id is unknown, so it is
        // for fresh sessions only; `--session` takes a file Flotilla has verified.
        // No prompt flag: a leading `@` on argv is read as a file, even after `--`.
        AgentKind::Pi => AgentDescriptor {
            kind,
            display_name: "Pi".into(),
            binary_name: "pi".into(),
            settings_key: "pi".into(),
            model_flag: Some(FlagSpec { token: "--model".into(), style: FlagStyle::SeparateTokens }),
            effort_flag: Some(EffortFlagSpec {
                style: EffortFlagStyle::Flag {
                    spec: FlagSpec { token: "--thinking".into(), style: FlagStyle::SeparateTokens },
                },
            }),
            prompt_flag: None,
            plan_mode_flags: vec![],
            plan_via_initial_input: false,
            always_flags: vec![],
            name_flag: None,
            host_instructions_style: HostInstructionsStyle::AppendSystemPromptFlag,
            model_catalog_format: ModelCatalogFormat::PiListModels,
            session_discovery_format: SessionDiscoveryFormat::PiExtension,
            // Every reasoning model takes these; `xhigh` and `max` are opt-in per
            // model and `--list-models` doesn't say which models have them.
            effort_levels: vec![
                AgentEffort::Off,
                AgentEffort::Minimal,
                AgentEffort::Low,
                AgentEffort::Medium,
                AgentEffort::High,
            ],
            effort_labels: vec![],
            fallback_models: vec![],
            multiline_newline: vec![0x0A],
            resume: AgentResumeStrategy::Assignable {
                assign: FlagSpec { token: "--session-id".into(), style: FlagStyle::SeparateTokens },
                resume: FlagSpec { token: "--session".into(), style: FlagStyle::SeparateTokens },
                placement: ArgumentPlacement::AppendFlags,
            },
            resume_restores_model: true,
            accessibility_id_prefix: "Settings.Pi".into(),
        },
    }
}
