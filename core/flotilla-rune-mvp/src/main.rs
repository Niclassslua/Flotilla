#![forbid(unsafe_code)]

mod models;
mod components;
mod views;
mod api;

use rune::{AppSpec, Cx, El};
use views::MainView;
use flotilla_core::session::lifecycle::{SessionEngine, SessionRuntimeConfig};
use std::path::Path;
use std::sync::Mutex;

struct AppState {
    main_view: MainView,
    engine: Mutex<Option<SessionEngine>>,
    selected_session_id: Option<String>,
}

impl AppState {
    fn new() -> Self {
        // Initialize the SessionEngine with in-memory database
        let support_dir = Path::new("/tmp/flotilla-rune");
        let _ = std::fs::create_dir_all(support_dir);

        let config = SessionRuntimeConfig::memory_default(support_dir);
        let engine = SessionEngine::open(config).ok();

        let sessions = if let Some(ref eng) = engine {
            api::SessionAPI::fetch_sessions_from_engine(eng)
        } else {
            vec![]
        };

        let main_view = MainView {
            sessions: sessions.clone(),
        };

        Self {
            main_view,
            engine: Mutex::new(engine),
            selected_session_id: None,
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
    state.main_view.render()
}

fn main() {
    rune::run(AppSpec::<AppState> {
        ..AppSpec::new("Flotilla Rune MVP", (800.0, 600.0), AppState::default, view)
    });
}
