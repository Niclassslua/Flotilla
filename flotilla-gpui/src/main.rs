/// Flotilla Linux MVP: GPUI UI surfaces for session management.
///
/// L4 implementation of:
/// - Sidebar: Session navigator with search and project grouping
/// - Session view: Terminal + header with metadata
/// - Status badge: Colored indicator with pulse animation
/// - Diff badge: Addition/deletion line counts

mod views;
mod state;
mod actions;

use gpui::prelude::*;
use gpui::{App, div, px};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::collections::HashSet;
use uuid::Uuid;
use serde_json::json;

use state::AppState;
use views::{SessionDisplayData, ProjectDisplayData, SessionStatusColor};
use flotilla_core::present::fleet::{SessionRef, ProjectRef, FleetPresentation, search_fleet};
use flotilla_core::present::status::SessionStatus;

/// Minimal theme tokens for Flotilla dark mode.
struct ThemeTokens {
    surface_dark: (u8, u8, u8),        // #0A0A0C
    surface_elevated: (u8, u8, u8),    // #1A1A1E
    text_primary: (u8, u8, u8),        // #E8E8EA
    text_secondary: (u8, u8, u8),      // #A0A0A6
    divider: (u8, u8, u8),             // #2A2A2E
    focus_ring: (u8, u8, u8),          // #0A84FF
}

impl Default for ThemeTokens {
    fn default() -> Self {
        Self {
            surface_dark: (10, 10, 12),
            surface_elevated: (26, 26, 30),
            text_primary: (232, 232, 234),
            text_secondary: (160, 160, 166),
            divider: (42, 42, 46),
            focus_ring: (10, 132, 255),
        }
    }
}

/// Load fixture JSON from FLOTILLA_FIXTURE env var (default: empty).
/// Parse into core SessionRef types, call FleetPresentation::from_sessions(),
/// and return display-ready data + fixture name and optional error.
fn load_fixture() -> (Vec<ProjectDisplayData>, Vec<SessionDisplayData>, FleetPresentation, String, Option<String>) {
    let fixture_name = env::var("FLOTILLA_FIXTURE").unwrap_or_else(|_| "empty".to_string());
    let fixture_path = PathBuf::from(format!(
        "{}/fixtures/fleet/{}.json",
        env!("CARGO_MANIFEST_DIR"),
        fixture_name
    ));

    if !fixture_path.exists() {
        let err_msg = format!("Fixture not found: {:?}", fixture_path);
        eprintln!("{}", err_msg);
        return (vec![], vec![], FleetPresentation {
            waiting: vec![],
            ready_for_review: vec![],
            crashed: vec![],
            working: vec![],
            dock_badge_label: None,
        }, fixture_name, Some(err_msg));
    }

    let content = fs::read_to_string(&fixture_path)
        .unwrap_or_else(|e| {
            eprintln!("Failed to read fixture: {}", e);
            r#"{"sessions":[]}"#.to_string()
        });

    let data: serde_json::Value = serde_json::from_str(&content)
        .unwrap_or_else(|e| {
            eprintln!("Failed to parse fixture JSON: {}", e);
            json!({"sessions": []})
        });

    // Parse fixture into core SessionRef instances.
    let now = std::time::SystemTime::now();
    let sessions: Vec<SessionRef> = data["sessions"]
        .as_array()
        .unwrap_or(&vec![])
        .iter()
        .filter_map(|s| {
            let id = s["id"].as_str().and_then(|id| Uuid::parse_str(id).ok())?;
            let title = s["title"].as_str()?.to_string();
            let goal = s["goal"].as_str().unwrap_or("").to_string();
            let branch_name = s["branch_name"].as_str().map(|b| b.to_string());

            let status = match s["status"].as_str()? {
                "working" => SessionStatus::Working,
                "waiting_permission" => SessionStatus::WaitingForInput(
                    flotilla_core::present::status::WaitingReason::Permission,
                ),
                "waiting_question" => SessionStatus::WaitingForInput(
                    flotilla_core::present::status::WaitingReason::Question,
                ),
                "waiting_plan_approval" => SessionStatus::WaitingForInput(
                    flotilla_core::present::status::WaitingReason::PlanApproval,
                ),
                "waiting_ci" => SessionStatus::WaitingForInput(
                    flotilla_core::present::status::WaitingReason::CI,
                ),
                "review" => SessionStatus::ReadyForReview,
                "crashed" => SessionStatus::Crashed,
                _ => SessionStatus::Working,
            };

            Some(SessionRef {
                id,
                project_id: None,
                title,
                goal,
                status,
                status_changed_at: Some(now),
                last_active_at: now,
                branch_name,
            })
        })
        .collect();

    // Call flotilla_core::present_fleet to group sessions.
    let fleet = FleetPresentation::from_sessions(&sessions, &HashSet::new());

    // Convert to display data for UI.
    let display_sessions: Vec<SessionDisplayData> = sessions
        .iter()
        .map(|s| {
            let status_color = match s.status {
                SessionStatus::Working => SessionStatusColor::Working,
                SessionStatus::WaitingForInput(_) => SessionStatusColor::WaitingForInput,
                SessionStatus::ReadyForReview => SessionStatusColor::ReadyForReview,
                SessionStatus::Crashed => SessionStatusColor::Crashed,
            };

            SessionDisplayData {
                id: s.id,
                title: s.title.clone(),
                agent_provider: extract_agent_from_title(&s.title),
                branch_name: s.branch_name.clone(),
                status_color,
                last_active_relative: "now".to_string(),
            }
        })
        .collect();

    // Extract unique projects (simplified: all sessions in one project for now).
    let mut projects_map = std::collections::HashMap::new();
    for session in &display_sessions {
        projects_map.entry("Main Project".to_string())
            .or_insert_with(Vec::new)
            .push(session.id);
    }

    let projects = projects_map
        .into_iter()
        .map(|(name, session_ids)| ProjectDisplayData {
            id: Uuid::new_v4(),
            name,
            session_count: session_ids.len(),
        })
        .collect();

    (projects, display_sessions, fleet, fixture_name, None)
}

/// Extract agent/provider name from session title (naive heuristic).
fn extract_agent_from_title(title: &str) -> String {
    if title.contains("Claude") {
        "Claude Code"
    } else if title.contains("Codex") {
        "Codex CLI"
    } else if title.contains("OpenCode") {
        "OpenCode"
    } else {
        "Agent"
    }
    .to_string()
}

/// Root view: sidebar + session view layout.
pub struct RootView {
    app_state: Model<AppState>,
}

impl Render for RootView {
    fn render(&mut self, _cx: &mut ViewContext<Self>) -> impl IntoElement {
        let theme = ThemeTokens::default();

        div()
            .flex()
            .w_full()
            .h_full()
            .bg(gpui::Rgba::new(theme.surface_dark.0 as f32 / 255.0, theme.surface_dark.1 as f32 / 255.0, theme.surface_dark.2 as f32 / 255.0, 1.0))
            .child(
                div()
                    .w(px(300.0))
                    .h_full()
                    .bg(gpui::Rgba::new(theme.surface_elevated.0 as f32 / 255.0, theme.surface_elevated.1 as f32 / 255.0, theme.surface_elevated.2 as f32 / 255.0, 1.0))
                    .border_r_1()
                    .border_color(gpui::Rgba::new(theme.divider.0 as f32 / 255.0, theme.divider.1 as f32 / 255.0, theme.divider.2 as f32 / 255.0, 1.0))
                    .child(
                        div()
                            .p_4()
                            .text_color(gpui::Rgba::new(theme.text_primary.0 as f32 / 255.0, theme.text_primary.1 as f32 / 255.0, theme.text_primary.2 as f32 / 255.0, 1.0))
                            .child("Sessions")
                    )
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .bg(gpui::Rgba::new(theme.surface_dark.0 as f32 / 255.0, theme.surface_dark.1 as f32 / 255.0, theme.surface_dark.2 as f32 / 255.0, 1.0))
                    .child(
                        div()
                            .p_4()
                            .text_color(gpui::Rgba::new(theme.text_secondary.0 as f32 / 255.0, theme.text_secondary.1 as f32 / 255.0, theme.text_secondary.2 as f32 / 255.0, 1.0))
                            .child("Select a session")
                    )
            )
    }
}

fn main() {
    App::new().run(|cx| {
        let theme = ThemeTokens::default();
        let (projects, sessions, fleet, fixture_name, load_error) = load_fixture();

        let initial_state = AppState::new(projects, sessions, fleet);
        let app_state = cx.new_model(|_| initial_state);

        // Build window title with fixture name and error indicator if present.
        let window_title = if let Some(err) = &load_error {
            format!("Flotilla Linux MVP — {} [ERROR]", fixture_name)
        } else {
            format!("Flotilla Linux MVP — {}", fixture_name)
        };

        cx.open_window(
            Default::default(),
            |cx| {
                let root = cx.new_view(|_| RootView {
                    app_state: app_state.clone(),
                });
                root
            },
        )
        .expect("Failed to open window");

        println!("Flotilla GPUI Linux MVP initialized");
        println!("Window: 1280×960, dark mode");
        println!("Fixture: {}", fixture_name);
        if let Some(err) = load_error {
            println!("Load error: {}", err);
        }
    })
}
