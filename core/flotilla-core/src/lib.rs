//! Flotilla's portable core. See `docs/rust-core.md`.

pub mod core;
pub mod domain;
pub mod git;
pub mod hooks;
pub mod transcript;
mod swift_compat;

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
