# Rune shell interfaces for S1–S8 (S0 integration & S1 scope handoff)

`S0` / `S1` (Agent C) owns `core/flotilla-rune-mvp/src/main.rs`, `ui/mod.rs`, `ui/shell.rs`, `ui/sidebar.rs`, `api/mod.rs`, `core/flotilla-core/src/present/sidebar.rs`, and `design/tokens.json`. Send integration wiring patches for those files through `S0`.

## Shared scope and presentation interface

Defined in `core/flotilla-core/src/present/sidebar.rs`:

- `FleetSmartList` (`NeedsYou`, `Working`, `Ready`):
  - `FleetSmartList::ALL`, `.title()`, `.slug()`, `.matches(session, ci_needs_you)`, `.filter(sessions, ci_needs_you)`
  - `NeedsYou` matches `WaitingForInput`, `Crashed`, or any session ID in `ci_needs_you` (the hook for `S5` / `S3`).
- `FleetGroup` (`All`, `Project(String)`, `General`):
  - `.raw_value()`, `FleetGroup::from_raw(raw)`, `.project_id()`, `.prune(&valid_project_ids)`
- `SessionScope` (`group: FleetGroup`, `smart_list: Option<FleetSmartList>`):
  - `.is_everything()`, `.apply(sessions, projects, ci_needs_you) -> Vec<&CoreSessionRecord>`, `.empty_description()`
- `SessionGroupChip` & `session_group_chips(projects, sessions)`:
  - Always starts with `All` (`sessions.len()`), followed by projects with `count > 0` sorted case-insensitively by name, followed by `General` if any sessions have no matching project.

Defined on `AppState` (`core/flotilla-rune-mvp/src/main.rs`) and `ui::shell::Presentation`:

- `Presentation` (`Focus`, `Grid`, `Board`; default `Focus`)
- `Destination::AllSessions`, `Destination::SmartList(FleetSmartList)`, and `Destination::is_collection()`
- `s.session_group: FleetGroup` — active group chip; preserved across `Focus <-> Grid <-> Board` switches and pruned when a project is removed.
- `s.grid_membership: Vec<String>` — ordered Grid tile membership; preserved across `Focus <-> Grid <-> Board` switches and pruned when sessions are deleted.
- `s.focused_session_id: Option<String>` — last focused session ID; restored when returning to `Presentation::Focus` inside `AllSessions` or `SmartList(_)`.
- `s.ci_needs_you: HashSet<String>` — CI-derived attention set (`S5` -> `S3` / `S1`).
- `s.session_scope() -> SessionScope` — resolves `Destination::SmartList` + `s.session_group`, `Destination::Project` -> `FleetGroup::Project(id)`, or `s.session_group`.
- `s.scoped_sessions() -> Vec<&CoreSessionRecord>` — applies `s.session_scope()` to `s.sessions` with `s.projects` and `s.ci_needs_you`.
- `s.set_session_group(group)`, `s.set_presentation(presentation)`, `s.toggle_presentation(presentation)`, `s.toggle_grid_membership(session_id)`.
- `s.active_project()` returns `Some(project)` in `AllSessions` / `SmartList(_)` when `s.session_group == FleetGroup::Project(id)`, enabling the project tool rail and New Session project prefill; returns `None` for `All` and `General`.

## Widget keys

| Surface | Stable keys |
| --- | --- |
| Navigator scope rows | `all-sessions`, `smart-list-needs-you`, `smart-list-working`, `smart-list-ready` |
| Session group bar | `sessions-group-bar`, `sessions-group-all`, `sessions-group-project-<UUID>`, `sessions-group-general`, `grid-controls` (when `Presentation::Grid`) |
| Presentations (reserved for S2 / S3) | `grid-view`, `grid-tile-<UUID>`, `board-view`, `board-card-<UUID>` |

## S0 integration points for Waves 1–2

- **`S2 · Grid` (`ui/grid.rs`)**:
  - Render inside `ui/shell.rs::destination` when `Destination::AllSessions | Destination::SmartList(_)` and `Presentation::Grid` (replacing `collection_placeholder`).
  - Populate `grid-controls` inside `session_group_bar(s)` when `s.presentation == Presentation::Grid`.
  - Enable `show-grid` in `ui/shell.rs::global_bar` with `.checked(s.destination.is_collection() && s.presentation == Presentation::Grid)` and `.on_press(|s: &mut AppState| s.toggle_presentation(Presentation::Grid))`.
- **`S3 · Board` (`ui/board.rs`)**:
  - Render inside `ui/shell.rs::destination` when `Destination::AllSessions | Destination::SmartList(_)` and `Presentation::Board` (replacing `collection_placeholder`).
  - Enable `show-board` in `ui/shell.rs::global_bar` with `.checked(s.destination.is_collection() && s.presentation == Presentation::Board)` and `.on_press(|s: &mut AppState| s.toggle_presentation(Presentation::Board))`.
- **`S4 / S5` (Inspector tabs)**:
  - Add tab switcher in `ui/inspector.rs` and submit minimal `AppState` / `api/mod.rs` wiring to `S0`.
- **`S6 / S7a / S7b` (Home, Project Overview, Project Tools)**:
  - Route `Destination::Home`, `Destination::Project(id)`, and `Destination::ProjectTool(id, tool)` in `ui/shell.rs::destination`.
- **`S8` (Settings & Session Handoff)**:
  - Enable `settings` in `ui/shell.rs::global_bar`, add modal/overlay routing in `ui/mod.rs` / `main.rs`, and wire `s.session_group` persistence if desired via `FleetGroup::from_raw` / `raw_value`.
