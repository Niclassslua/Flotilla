/// UniFFI bridge: Rust types ↔ FFI-safe types for Swift integration.
///
/// UniFFI doesn't support UUID, HashSet, or SystemTime directly, so we map them to:
/// - UUID → String (hex format)
/// - HashSet → Vec (deduplicated by caller if needed)
/// - SystemTime → i64 (milliseconds since UNIX_EPOCH)

use std::collections::HashSet;
use std::time::SystemTime;
use uuid::Uuid;

use crate::present::fleet::{
    FleetPresentation as RustFleetPresentation,
    ProjectRef as RustProjectRef,
    SessionRef as RustSessionRef,
    search_fleet as rust_search_fleet,
};
use crate::present::status::{
    SessionStatus as RustSessionStatus,
    StatusPresentation as RustStatusPresentation,
    WaitingReason as RustWaitingReason,
};

// === FFI Types ===

#[derive(Clone, Debug)]
pub struct ProjectRef {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct SessionRef {
    pub id: String,
    pub project_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub status: String,
    pub waiting_reason: Option<String>,
    pub status_changed_at_ms: Option<i64>,
    pub last_active_at_ms: i64,
    pub branch_name: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StatusPresentation {
    pub label: String,
    pub compact_label: Option<String>,
    pub glyph: String,
    pub is_waiting: bool,
    pub color_dark_hex: String,
    pub color_light_hex: String,
}

#[derive(Clone, Debug)]
pub struct FleetPresentation {
    pub waiting: Vec<String>,
    pub ready_for_review: Vec<String>,
    pub crashed: Vec<String>,
    pub working: Vec<String>,
    pub dock_badge_label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ProjectGroup {
    pub project: ProjectRef,
    pub sessions: Vec<String>,
    pub is_collapsed: bool,
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub projects: Vec<ProjectGroup>,
    pub general_sessions: Vec<String>,
}

// === Conversion Helpers ===

fn ms_to_system_time(ms: i64) -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64)
}

fn session_ref_from_ffi(ffi: &SessionRef) -> RustSessionRef {
    let status = match ffi.status.as_str() {
        "Working" => RustSessionStatus::Working,
        "WaitingForInput" => {
            let reason = match ffi.waiting_reason.as_ref().map(|s| s.as_str()) {
                Some("Permission") => RustWaitingReason::Permission,
                Some("Question") => RustWaitingReason::Question,
                Some("PlanApproval") => RustWaitingReason::PlanApproval,
                Some("CI") => RustWaitingReason::CI,
                _ => RustWaitingReason::Permission,
            };
            RustSessionStatus::WaitingForInput(reason)
        }
        "ReadyForReview" => RustSessionStatus::ReadyForReview,
        "Crashed" => RustSessionStatus::Crashed,
        _ => RustSessionStatus::Working,
    };

    RustSessionRef {
        id: Uuid::parse_str(&ffi.id).unwrap_or_default(),
        project_id: ffi
            .project_id
            .as_ref()
            .and_then(|id| Uuid::parse_str(id).ok()),
        title: ffi.title.clone(),
        goal: ffi.goal.clone(),
        status,
        status_changed_at: ffi.status_changed_at_ms.map(ms_to_system_time),
        last_active_at: ms_to_system_time(ffi.last_active_at_ms),
        branch_name: ffi.branch_name.clone(),
    }
}

fn status_presentation_to_ffi(sp: &RustStatusPresentation) -> StatusPresentation {
    let color_dark_hex = crate::present::status::rgb_to_hex(sp.color_dark.0, sp.color_dark.1, sp.color_dark.2);
    let color_light_hex = crate::present::status::rgb_to_hex(sp.color_light.0, sp.color_light.1, sp.color_light.2);

    StatusPresentation {
        label: sp.label.to_string(),
        compact_label: sp.compact_label.map(|s| s.to_string()),
        glyph: sp.glyph.to_string(),
        is_waiting: sp.is_waiting,
        color_dark_hex,
        color_light_hex,
    }
}

// === FFI Functions (called by scaffolding-generated wrappers) ===

pub fn present_fleet(sessions: Vec<SessionRef>, ci_failing_ids: Vec<String>) -> FleetPresentation {
    let rust_sessions: Vec<RustSessionRef> = sessions
        .iter()
        .map(session_ref_from_ffi)
        .collect();

    let ci_failing: HashSet<Uuid> = ci_failing_ids
        .iter()
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect();

    let result = RustFleetPresentation::from_sessions(&rust_sessions, &ci_failing);

    FleetPresentation {
        waiting: result.waiting.iter().map(|id| id.to_string()).collect(),
        ready_for_review: result.ready_for_review.iter().map(|id| id.to_string()).collect(),
        crashed: result.crashed.iter().map(|id| id.to_string()).collect(),
        working: result.working.iter().map(|id| id.to_string()).collect(),
        dock_badge_label: result.dock_badge_label,
    }
}

pub fn search_fleet(
    projects: Vec<ProjectRef>,
    sessions: Vec<SessionRef>,
    query: String,
    collapsed_project_ids: Vec<String>,
) -> SearchResult {
    let rust_projects: Vec<RustProjectRef> = projects
        .iter()
        .map(|p| RustProjectRef {
            id: Uuid::parse_str(&p.id).unwrap_or_default(),
            name: p.name.clone(),
        })
        .collect();

    let rust_sessions: Vec<RustSessionRef> = sessions
        .iter()
        .map(session_ref_from_ffi)
        .collect();

    let collapsed_ids: HashSet<Uuid> = collapsed_project_ids
        .iter()
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect();

    let result = rust_search_fleet(&rust_projects, &rust_sessions, &query, &collapsed_ids);

    let project_groups = result
        .projects
        .iter()
        .map(|pg| ProjectGroup {
            project: ProjectRef {
                id: pg.project.id.to_string(),
                name: pg.project.name.clone(),
            },
            sessions: pg.sessions.iter().map(|id| id.to_string()).collect(),
            is_collapsed: pg.is_collapsed,
        })
        .collect();

    SearchResult {
        projects: project_groups,
        general_sessions: result.general_sessions.iter().map(|id| id.to_string()).collect(),
    }
}

pub fn status_for(status: Option<String>, waiting_reason: Option<String>) -> StatusPresentation {
    let rust_status = match status.as_ref().map(|s| s.as_str()) {
        None => None,
        Some("Working") => Some(RustSessionStatus::Working),
        Some("WaitingForInput") => {
            let reason = match waiting_reason.as_ref().map(|s| s.as_str()) {
                Some("Permission") => RustWaitingReason::Permission,
                Some("Question") => RustWaitingReason::Question,
                Some("PlanApproval") => RustWaitingReason::PlanApproval,
                Some("CI") => RustWaitingReason::CI,
                _ => RustWaitingReason::Permission,
            };
            Some(RustSessionStatus::WaitingForInput(reason))
        }
        Some("ReadyForReview") => Some(RustSessionStatus::ReadyForReview),
        Some("Crashed") => Some(RustSessionStatus::Crashed),
        Some(_) => None,
    };

    let presentation = RustStatusPresentation::for_status(rust_status);
    status_presentation_to_ffi(&presentation)
}




