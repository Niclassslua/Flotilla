#![forbid(unsafe_code)]

mod models;
mod components;
mod views;
mod api;

use rune::{AppSpec, Cx, El};
use views::MainView;

struct AppState {
    main_view: MainView,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            main_view: MainView::with_mock_data(),
        }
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
