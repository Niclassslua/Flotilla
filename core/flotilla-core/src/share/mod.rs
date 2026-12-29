//! Session sharing through hidden refs on the repository's origin. See `docs/session-sharing.md`.

pub mod package;
pub mod redact;
pub mod service;

#[cfg(test)]
mod interop_tests;
