/// GPUI view components for Flotilla Linux MVP.

pub mod sidebar;
pub mod session_view;
pub mod status_badge;
pub mod diff_badge;
pub mod create_session;

pub use sidebar::{Sidebar, SidebarState, SessionDisplayData, ProjectDisplayData, SessionStatusColor};
pub use session_view::{SessionView, SessionMetadata, AgentKind, AgentEffort, SessionStatusBadge, TerminalState, WaitingReason};
pub use status_badge::{StatusBadge, StatusColor};
pub use diff_badge::{DiffBadge, DiffStats, DiffState};
pub use create_session::{CreateSessionView, CreateSessionForm, ProjectOption};
