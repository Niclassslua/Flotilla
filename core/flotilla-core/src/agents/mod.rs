//! Agent descriptors, launch planning, effort levels, model catalogs, and helpers.
//!
//! Mirrors (and replaces) Swift's `AgentKit` plus app-side launch/awareness logic.
//! See `docs/rust-core-agents.md` and `docs/providers/`.

pub mod descriptor;
pub mod launch;

pub use descriptor::{
    agent_descriptor, all_agent_descriptors, AgentDescriptor, AgentResumeStrategy, ArgumentPlacement,
    EffortFlagSpec, EffortFlagStyle, EffortLabelEntry, FlagSpec, FlagStyle, HostInstructionsStyle,
};
pub use launch::{
    augmented_path, host_awareness_instructions, host_awareness_launch_arguments, launch_plan,
    LaunchPlan, LaunchRequest, ResumeIntent,
};
