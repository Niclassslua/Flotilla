# Rune shell interfaces for L4–L7

L3 owns `core/flotilla-rune-mvp/src/main.rs`, `ui/mod.rs`, `ui/sidebar.rs`, `ui/shell.rs`, and integration edits in `api/mod.rs` and `design/tokens.json`. Send changes to those files through L3. L2 owns the gallery scripts and shared gallery fixtures. L8 owns the shared lifecycle harness.

| Slice | Selection and commands | Overlay and focus | Results |
| --- | --- | --- | --- |
| L4 · Focus (`ui/session.rs`) | Read `s.selected` and resolve it in `s.sessions`. Use `s.request(Request::…)` for session lifecycle actions, capturing the session ID in the callback. Keep the existing `inspector_open` and `refresh_diff()` integration with L7. | Use the shared `open_confirmation(confirmation, tx)` and `dismiss_overlay(tx)` for destructive confirmations. Keep the live pane key `session-terminal`. | `s.terminal` contains its session ID. Render or route input only for the selected session. The service publishes updated records through `Update::Batch`. |
| L5 · New Session (`ui/create.rs`) | Keep `s.open_create(tx)` as the entry point used by Ctrl+N, the pinned button, and L6. Read `s.active_project()` for unambiguous project context, then initialize the existing `SessionDraft`. Keep `s.create()` and `Request::Create` as the launch path. | The existing modal opens on `directory`; L5 can move initial focus to `goal` through the shared entry point. Use `dismiss_overlay(tx)` on Cancel. Send changes for Launch and Stay and launch failure handling through L3's service update handler. | A create batch carries the created ID in `SessionCreated`. Route a successful normal launch through `s.select(id)`. A stay action keeps the draft overlay and its focus. |
| L6 · Palette (`ui/palette.rs`) | Read `s.sessions`, `s.projects`, `s.selected`, and `s.active_project()`. Use `s.select(id)`, `s.navigate(Destination::Project(id))`, `s.navigate(Destination::Home)`, and `s.open_create(tx)`. Use the same command availability as the toolbar. | Own the palette view and filter/highlight state. L3 integrates it into the shared modal and key routing. Capture origin with `remember_overlay_focus(tx)` once per overlay chain. Use `dismiss_overlay(tx)` to return focus and retain the original origin on palette → launcher. Navigation to a different live session should focus its terminal explicitly after selection. | Resolve the ID against the current catalog at activation. A result from an earlier render can disappear before activation. |
| L7 · Changes (`ui/inspector.rs`) | Use `s.selected` to resolve the current session and its `working_directory`. Use `inspector_open` and `refresh_diff()` for the existing toggle and refresh. Coordinate the toggle with L4. | The drawer is a sibling of Focus inside `detail-column`. Return keyboard focus to the Changes toggle or the same live terminal when closing. Use the shared overlay routing for discard confirmation. | `diff_rx` currently returns the initiating session ID and is dropped on destination changes. Capture both ID and worktree path for new requests, including mutations, and compare them before applying UI results. Never derive the mutation target from selection at completion. |

`s.selected` remains the Focus session ID. `s.active_project()` resolves a project record from the Navigator selection, including a collection entirely within one project. `Destination` owns the current detail and history. Search and disclosure only affect the Navigator list. The shell keeps the same session selected while a collection is marked.

## Widget keys

| Surface | Stable keys |
| --- | --- |
| Global bar | `global-bar`, `global-bar-logo`, `toggle-navigator`, `global-back`, `global-forward`, `keep-awake`, `show-grid`, `show-board`, `global-command-palette`, `settings` |
| Rail and content | `project-tool-rail`, `tool-home`, `tool-git`, `tool-issues`, `tool-files`, `tool-skills`, `tool-rules`, `detail-column`, `banner-stack`, `project-overview`, `project-tool-view` |
| Navigator | `sidebar`, `search-bar`, `search`, `clear-search`, `sidebar-list`, `project-<UUID>`, `project-disclosure-<UUID>`, `session-row-<UUID>`, `new-session` |
| Focus | `session-view`, `session-header`, `session-title`, `terminal-surface`, `session-terminal`, `toggle-diff` |
| New Session and confirmation | `modal-backdrop`, `create-session-modal`, `directory`, `goal`, `create-session`, `delete-confirmation`, `restart-fresh-confirmation` |
| Palette | Reserve `command-palette-modal`, `palette-search`, and `palette-session-<UUID>` for L6. |
| Changes | `changes-inspector` |

Use the [L2 fixture-to-screen mapping](desktop-ui-parity-gallery.md) unchanged. Named fixtures render a selected session or Home and do not start PTYs. Use an isolated non-fixture profile for create, overlay focus restoration, and live terminal checks.

## L4 and L7 Changes toggle

The Focus owner should connect the existing `toggle-diff` control in `ui/session.rs` with `.on_press_tx(super::inspector::toggle)`. L7’s callback owns drawer opening and closing, refresh, and focus return to the original live terminal. Preserve `toggle-diff` for the gallery and the lifecycle harness.
