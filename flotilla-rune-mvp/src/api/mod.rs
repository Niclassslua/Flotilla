use crate::models::{Session, Diff};

/// Placeholder for session fetching from Rust core.
/// In Phase 2, this will be replaced with actual FFI calls to flotilla-core.
pub struct SessionAPI;

impl SessionAPI {
    /// Mock session fetch. Replace with actual Rust core integration.
    pub fn fetch_sessions() -> Vec<Session> {
        vec![
            Session::new(
                "sess-1".to_string(),
                "Phase 2 Parity Testing".to_string(),
                "phase-2/parity".to_string(),
            )
            .with_description("Validating macOS—Rune UI parity".to_string()),
            Session::new(
                "sess-2".to_string(),
                "Linux Support Setup".to_string(),
                "feature/linux-support".to_string(),
            ),
        ]
    }

    /// Mock diff fetch. Replace with actual diff calculation.
    pub fn fetch_diff(_session_id: &str) -> Option<Diff> {
        Some(Diff::new(
            "main".to_string(),
            "HEAD".to_string(),
            12,
            456,
            34,
        ))
    }
}
