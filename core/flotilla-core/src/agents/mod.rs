//! Agent descriptors, launch planning, effort levels, model catalogs, and helpers.
//!
//! Consolidated single source of truth for agent CLI behavior (launch plans,
//! model catalogs, effort levels, session discovery, workspace trust, titles).
//! See `docs/rust-core.md` and `docs/providers/`.

pub mod descriptor;
pub mod discovery;
pub mod effort;
pub mod fetch;
pub mod launch;
pub mod models;
pub mod title;
pub mod trust;

pub use descriptor::{
    agent_descriptor, agent_supports_plan_mode, all_agent_descriptors, AgentDescriptor, AgentResumeStrategy, ArgumentPlacement,
    EffortFlagSpec, EffortFlagStyle, EffortLabelEntry, FlagSpec, FlagStyle, HostInstructionsStyle,
    ModelCatalogFormat, SessionDiscoveryFormat,
};
pub use discovery::{
    discover_session_metadata, session_title_for_id, DiscoveredSessionMeta, SessionTitleLookup,
};
pub use effort::{
    clamp_effort, effort_invocation_hint, effort_label, effort_options, effort_static_options,
    effort_summary, effort_supported_levels, effort_supports, AgentEffortOption,
};
pub use fetch::{
    fetch_model_families, fetch_model_families_with_runner, fetch_model_profiles,
    fetch_model_profiles_with_runner, AgentCommandResult, AgentCommandRunner,
};
pub use crate::runtime::path::augmented_path;
pub use launch::{
    host_awareness_instructions, host_awareness_launch_arguments, launch_plan,
    LaunchPlan, LaunchRequest, ResumeIntent,
};
pub use models::{
    cursor_family_display_name, group_antigravity_models, group_cursor_models,
    model_family_resolved_slug, parse_antigravity_effort_levels, parse_antigravity_model_entries,
    parse_claude_initialize_models, parse_codex_model_catalog, parse_cursor_model_list,
    parse_opencode_model_list, parse_opencode_verbose_model_list, parse_pi_model_table, static_antigravity_groups,
    static_cursor_groups, static_fallback_models, static_fallback_profiles, AgentModelProfile,
    ModelFamily, ModelFamilyVariant, ModelSlugEntry,
};
pub use title::synthesize_title;
pub use trust::{
    antigravity_candidate_paths, antigravity_default_settings_path,
    ensure_antigravity_workspace_trusted, TrustError,
};
