#![forbid(unsafe_code)]

mod models;
mod components;
mod views;
mod api;

use rune::{AppSpec, Cx, El};
use views::MainView;

#[derive(Default)]
struct AppState {
    main_view: MainView,
}

fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
    state.main_view.render()
}

fn main() {
    rune::run(AppSpec::<AppState> {
        ..AppSpec::new("Flotilla Rune MVP", (800.0, 600.0), AppState::default, view)
    });
}
