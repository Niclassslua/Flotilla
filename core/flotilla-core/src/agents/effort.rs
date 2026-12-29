//! Reasoning-effort options, labels, clamping, and CLI invocation hints,
//! all derived from `AgentDescriptor`.

use super::descriptor::agent_descriptor;
use super::models::AgentModelProfile;
use crate::domain::{AgentEffort, AgentKind};

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AgentEffortOption {
    pub level: AgentEffort,
    pub label: String,
    pub summary: String,
    pub is_model_default: bool,
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_supported_levels(agent: AgentKind) -> Vec<AgentEffort> {
    agent_descriptor(agent).effort_levels
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_supports(level: AgentEffort, agent: AgentKind) -> bool {
    effort_supported_levels(agent).contains(&level)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_label(level: AgentEffort, agent: AgentKind) -> String {
    agent_descriptor(agent).effort_label(level)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_summary(level: AgentEffort) -> String {
    match level {
        AgentEffort::Off => "No reasoning before the model answers.",
        AgentEffort::Minimal => "The least reasoning the model will do.",
        AgentEffort::Low => "Fast responses with lighter reasoning.",
        AgentEffort::Medium => "Balances speed and depth for everyday tasks.",
        AgentEffort::High => "Greater reasoning depth for complex problems.",
        AgentEffort::Xhigh => "Extra reasoning depth for hard problems.",
        AgentEffort::Max => "Maximum reasoning depth for the hardest tasks.",
        AgentEffort::Ultra => "Maximum reasoning with automatic task delegation.",
    }
    .to_string()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_static_options(agent: AgentKind) -> Vec<AgentEffortOption> {
    let descriptor = agent_descriptor(agent);
    descriptor
        .effort_levels
        .iter()
        .map(|&level| AgentEffortOption {
            level,
            label: descriptor.effort_label(level),
            summary: effort_summary(level),
            is_model_default: false,
        })
        .collect()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_invocation_hint(level: AgentEffort, agent: AgentKind) -> Option<String> {
    agent_descriptor(agent).invocation_hint(level)
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn effort_options(
    agent: AgentKind,
    model: Option<String>,
    profiles: Vec<AgentModelProfile>,
) -> Vec<AgentEffortOption> {
    if !agent_descriptor(agent).supports_effort() {
        return vec![];
    }

    let slug = model.as_deref().map(str::trim).unwrap_or("");
    if !slug.is_empty() {
        if let Some(profile) = profiles.iter().find(|p| p.slug == slug) {
            return profile.effort_options.clone();
        }
    }

    let shared = options_shared_by_every_model(&profiles);
    if shared.is_empty() {
        effort_static_options(agent)
    } else {
        shared
    }
}

pub fn options_shared_by_every_model(profiles: &[AgentModelProfile]) -> Vec<AgentEffortOption> {
    let candidates: Vec<&AgentModelProfile> = profiles
        .iter()
        .filter(|p| !p.effort_options.is_empty())
        .collect();
    let Some(first) = candidates.first() else {
        return vec![];
    };

    first
        .effort_options
        .iter()
        .filter(|option| {
            candidates
                .iter()
                .all(|c| c.effort_options.iter().any(|o| o.level == option.level))
        })
        .map(|option| AgentEffortOption {
            level: option.level,
            label: option.label.clone(),
            summary: option.summary.clone(),
            is_model_default: false,
        })
        .collect()
}

#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn clamp_effort(level: AgentEffort, options: Vec<AgentEffortOption>) -> Option<AgentEffort> {
    if options.is_empty() {
        return None;
    }
    if options.iter().any(|o| o.level == level) {
        return Some(level);
    }
    options
        .iter()
        .min_by_key(|o| (o.level.rank() as i16 - level.rank() as i16).abs())
        .map(|o| o.level)
}
