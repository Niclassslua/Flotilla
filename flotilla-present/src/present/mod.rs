/// Fleet presentation logic: grouping, search, and prioritization.
pub mod fleet;
/// Session status presentation: mappings to color, label, and glyph.
pub mod status;

pub use fleet::{FleetPresentation, ProjectGroup, SearchResult, SessionRef, ProjectRef};
pub use status::{SessionStatus, WaitingReason, StatusPresentation, rgb_to_hex};
