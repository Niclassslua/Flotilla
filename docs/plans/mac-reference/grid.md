# Grid checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `mixed-statuses` and `empty` at `1280 × 820`. [GridView](../../../Flotilla/Features/Grid/GridView.swift) · [Toolbar controls](../../../Flotilla/Features/Grid/GridToolbarControls.swift) · [Tile chrome](../../../Flotilla/Features/Grid/SessionTileChrome.swift)

## Controls and order

1. **Group bar trailing controls (`SessionGroupBar`):** `GridLayout.Picker` (presets/custom columns×rows) → `Grid.DimButton` (dims inactive tiles) → Divider → `Grid.AddAllButton` (disabled when at capacity or all scoped sessions are already in grid) → `Grid.EmptyButton` (disabled when grid is empty).
2. **Grid canvas (`GridView`):** `columns × rows` tiles (`GridTile-<title>`).
3. **Per-tile chrome (`SessionTileChrome`):**
   - Header bar (`SessionBar-<title>`): Status indicator (`GridTile-<title>-Status`), Title (`SessionBar-<title>-Title`), Branch (`SessionBar-<title>-Branch`), Worktree (`SessionBar-<title>-Worktree`), Focus button (`GridTile-<title>-FocusButton` — opens session in Focus), Remove button (`GridTile-<title>-RemoveButton` — removes from grid without deleting).
   - Body (`TileTerminalBody`): Live `TerminalHostView(presentation: .grid, isFocused: isActive)` or `ContentUnavailableView("Agent Stopped")` with `Restart Session` button when no process is running.
   - Inactive tile overlay: Captures first click to activate the tile (`onActivate`) without forwarding the click to the underlying PTY.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `empty` → `Toolbar.ShowGrid`. | Shows `GridEmptyState` ("Your grid starts here") with `GridEmptyState.NewSession` button. | `GridEmptyState`, `GridEmptyState.NewSession` | `grid-empty-state` |
| Open `mixed-statuses` → `Toolbar.ShowGrid` (no tiles selected yet). | Shows `GridEmptyState` ("No sessions in the grid", "Select sessions from the sidebar, or add as many as fit ..."). | `GridEmptyState` | `grid-empty-state` |
| Press `Grid.AddAllButton`. | Populates tiles up to `dimensions.capacity` from `scopedSessions`. `GridView` and per-tile `SessionBar-<title>` appear. | `GridView`, `GridTile-<title>`, `GridTile-<title>-FocusButton`, `GridTile-<title>-RemoveButton` | `grid-view`, `grid-tile-<id>` |
| Press `Grid.EmptyButton`. | Clears `gridSelectedSessionIDs` and returns to `GridEmptyState`. | `Grid.EmptyButton`, `GridEmptyState` | `grid-empty-button` |
| Click inactive tile, then type; or press `GridTile-<title>-FocusButton`. | Clicking inactive tile activates it (`activeSessionID`) without sending click to PTY. Focus button navigates to Focus for that session. | `TileTerminalBody`, `GridTile-<title>-FocusButton` | `grid-tile-<id>` |

## States & Shortcuts

- **Empty / Scoped empty:** Distinct copy for `scope.isEverything` vs narrowed `SessionScope` (`"Nothing in this view"` + `scope.emptyDescription`).
- **Stopped / Crashed tile:** `Agent Stopped` placeholder with `Restart Session` button.
- **Drag-to-reorder & Sidebar toggle:** Tiles support drag-and-drop reordering (`onDropSession`); Navigator rows can toggle grid membership directly.
- **Shortcuts:** `⌃⌘2` switches to Grid Layout; pinch / `⌘+Scroll` zooms column count (`GridZoomGestures`).
- **Light / System appearance:** Tiles use `FlotillaColors.canvas` with `FlotillaGlassTint.terminal` and `8 pt` corner radius; active tile border highlights with accent.

## Verification

Captured on `mixed-statuses` and `empty`: [Empty Grid PNG](captures/empty.grid.dark.1280x820@1x.mac.png) · [Empty Grid AX](captures/empty.grid.dark.1280x820@1x.mac.ax.json) · [Populated Grid PNG](captures/mixed-statuses.grid.dark.1280x820@1x.mac.png) · [Populated Grid AX](captures/mixed-statuses.grid.dark.1280x820@1x.mac.ax.json) · [Grid Empty State PNG](captures/mixed-statuses.grid-empty.dark.1280x820@1x.mac.png).
