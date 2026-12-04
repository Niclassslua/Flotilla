# Fleet scope & session group bar checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `mixed-statuses` at `1280 × 820`. [Group bar](../../../Flotilla/Features/Shell/SessionGroupBar.swift) · [Scope model](../../../Flotilla/Features/Shell/FleetSmartList.swift) · [Navigator](../../../Flotilla/Features/Shell/WorkspaceNavigator.swift)

## Controls and order

`SessionGroupBar` is a fixed `40 pt` in-window bar directly above Grid and Board (never shown in Focus). Left-to-right:

1. **Group chips (`ScrollView(.horizontal)`):**
   - `Sessions.Group-All` — `"All"` + total session count (always present, accent tint when active).
   - `Sessions.Group-<project.name>` — one chip per project with `count > 0` (`ProjectMark` 15 pt + title + monospaced count). Projects with 0 sessions are omitted.
   - `Sessions.Group-General` — `"General"` (`tray` icon + count), shown only when `generalSessions` is non-empty.
2. **Grid controls (Grid only, hidden on Board):**
   - `GridLayout.Picker` (layout dimensions menu) + `Grid.DimButton` (dim inactive tiles), `2 pt` apart.
   - `Divider` (`16 pt` high).
   - `Grid.AddAllButton` (fill up to capacity from active scope) + `Grid.EmptyButton` (clear grid), `2 pt` apart.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `mixed-statuses`, press `Toolbar.ShowGrid`. | Group bar appears at `y = 52`, height `40 pt`. `Sessions.Group-All` is selected (`isSelected` trait, accent fill + 0.5 opacity border). | `SessionGroupBar`, `Sessions.GroupBar`, `Sessions.Group-All` | `sessions-group-bar`, `sessions-group-all` |
| Press `Sessions.Group-Flotilla`. | Active chip switches to `Sessions.Group-Flotilla`. Only Flotilla sessions remain in the grid/board scope; non-matching sessions are filtered out. | `Sessions.Group-Flotilla`, `WorkspaceNavigator.sessionGroup` | `sessions-group-<id>` |
| Switch from Grid to Board via `Toolbar.ShowBoard`. | `Sessions.Group-Flotilla` remains active. Grid-only trailing controls (`GridLayout.Picker`, `Grid.DimButton`, `Grid.AddAllButton`, `Grid.EmptyButton`) disappear without shifting the group chips. | `SessionGroupBar`, `Toolbar.ShowBoard` | `sessions-group-bar` |
| Select a smart list (`Needs You`, `Working`, `Ready`) via Workspace menu (`FleetSmartList`). | `SessionScope(group: sessionGroup, smartList: list)` composes both axes: e.g., `Flotilla` + `Needs You`. `DetailColumn` shows scoped empty state if 0 match. | `FleetSmartList`, `SessionScope` | `smart-list-<kind>` |

## States & Shortcuts

- **Empty states:** `SessionScope.emptyDescription` distinguishes all 6 combinations of `(group: .all | .project | .general, smartList: nil | .some(list))`.
- **Persistence:** `WorkspacePreferences.sessionGroup` persists `.all`, `.general`, or project UUID string; unknown UUIDs fall back to `.all`.
- **Shortcuts:** `⌃⌘1` Focus, `⌃⌘2` Grid, `⌃⌘3` Board, `⌘2` All Sessions (Focus). No dedicated shortcut for group chips.
- **Light / System appearance:** In Liquid Glass mode (`flotillaLiquidGlassEnabled`), bar background is `Color.clear` so it merges with the toolbar glass; when glass is off, uses `FlotillaColors.surface` (`opaque`). Active chip uses `FlotillaColors.accent` at `0.16` fill / `0.5` border.

## Verification

Captured on `mixed-statuses`: [Grid PNG](captures/mixed-statuses.grid.dark.1280x820@1x.mac.png) · [Grid AX](captures/mixed-statuses.grid.dark.1280x820@1x.mac.ax.json) · [Scoped Grid PNG](captures/mixed-statuses.grid-scoped.dark.1280x820@1x.mac.png) · [Scoped Grid AX](captures/mixed-statuses.grid-scoped.dark.1280x820@1x.mac.ax.json) · [Board PNG](captures/mixed-statuses.board.dark.1280x820@1x.mac.png) · [Board AX](captures/mixed-statuses.board.dark.1280x820@1x.mac.ax.json).
