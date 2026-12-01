/// Flotilla L1 presentation core: foundation for both M3 (Linux GPUI) and M4 (Mac cutover).
///
/// This crate contains pure Rust implementations of fleet presentation logic (session grouping,
/// search filtering) and status presentation (color/label/glyph mappings) that are used by both:
/// - Mac app (via Swift bridge with UniFFI)
/// - Linux GPUI client (direct Rust)
///
/// # Modules
///
/// - `present::status`: Session status → color/label/glyph mappings (40+ cases from DesignSystem)
/// - `present::fleet`: Fleet grouping (oldest-first, mutually-exclusive categories), search filtering

pub mod present;

pub mod uniffi_bridge;

// Re-export FFI types for UniFFI scaffolding to access
pub use uniffi_bridge::{
    FleetPresentation,
    ProjectGroup,
    ProjectRef,
    SearchResult,
    SessionRef,
    StatusPresentation,
    present_fleet,
    search_fleet,
    status_for,
};

uniffi::include_scaffolding!("lib");




