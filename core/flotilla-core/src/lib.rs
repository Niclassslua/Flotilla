//! Flotilla's portable core. See `docs/rust-core.md`.

pub mod core;
pub mod domain;

#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();
