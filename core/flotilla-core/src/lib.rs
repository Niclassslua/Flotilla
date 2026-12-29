//! Flotilla's portable core. See `docs/rust-core.md`.

pub mod agents;
pub mod ci;
pub mod core;
pub mod domain;
pub mod git;
pub mod hooks;
pub mod onboarding;
pub mod present;
pub mod project;
pub mod runtime;
pub mod session;
pub mod settings;
pub mod share;
pub mod store;
pub mod transcript;
mod swift_compat;

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
