# Board & Needs You checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `mixed-statuses` at `1280 × 820`. [KanbanViews](../../../Flotilla/Features/Projects/KanbanViews.swift) · [KanbanCard](../../../Flotilla/Features/Projects/KanbanCard.swift) · [KanbanStore](../../../Flotilla/Features/Projects/KanbanStore.swift) · [FleetAttention](../../../Flotilla/App/FleetAttention.swift)

## Controls and order

1. **Board (`KanbanBoardView`):** 4 status columns (`KanbanColumn.defaultStatusColumns()`), minimum width `280 pt` each (scrolls horizontally if window is narrower, otherwise shares width equally):
   - `Working` (`KanbanColumn-Working-Header`)
   - `Waiting` (`KanbanColumn-Waiting-Header`)
   - `Ready for Review` (`KanbanColumn-Ready for Review-Header`)
   - `Crashed` (`KanbanColumn-Crashed-Header`)
2. **Card (`KanbanCard-<title>`):** 5-band vertical layout:
   - Optional project eyebrow (shown only when `scope.group == .all` and rendered sessions span `> 1` project).
   - Provenance row (agent icon/name + elapsed time since `lastActiveAt`).
   - Title.
   - State row (status chip + trailing-aligned diff churn `DiffStatBadge` + optional `CIStatusGlyph`).
   - Optional branch row + optional last terminal output line.
3. **Needs You (`FleetAttention` & `FleetSmartList.needsYou`):**
   - `FleetSmartList.needsYou`: matches `waitingForInput || crashed || ciNeedsYou.contains(id)`.
   - `FleetAttention` (Dock badge, Menu Bar Extra, Home Needs You widget): `waiting` = `waitingForInput || ciFailing`, sorted oldest-first by `statusChangedAt ?? lastActiveAt` (so a session with red CI appears in `waiting` even if its agent status is `readyForReview` or `working`).

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `mixed-statuses` → `Toolbar.ShowBoard`. | `KanbanBoard` renders all 4 columns (`Working`, `Waiting`, `Ready for Review`, `Crashed`) respecting `SessionScope`. | `KanbanBoard`, `KanbanColumn-<title>-Header`, `KanbanCard-<title>` | `kanban-board`, `kanban-column-<status>` |
| Double-click a `KanbanCard-<title>`, or open its context menu. | Double-click opens the session in Focus. Context menu offers: `Open Session`, `Restart Session`, `Delete Session…`. | `KanbanCard-<title>` | `kanban-card-<id>` |
| Drag a card to another status column. | Legal transitions (`SessionStatusMachine`) persist via `AppStore.transition` and move the card; illegal transitions (e.g. `crashed` → `readyForReview`) leave the card in its original column. | `KanbanColumnView`, `SessionStatusMachine` | `kanban-board` |
| Trigger `Needs You` smart list (Workspace menu) or inspect `FleetAttention`. | `FleetSmartList.needsYou` filters to waiting, crashed, and CI-failing sessions. `FleetAttention` orders oldest-first and drives Dock badge (`waiting.count`). | `FleetSmartList.needsYou`, `FleetAttention` | `needs-you` |

## States & Shortcuts

- **No board:** `ContentUnavailableView("No Board")` if `selectedKanbanBoard == nil`.
- **Shortcuts:** `⌃⌘3` switches to Board Layout.
- **Light / System appearance:** Cards use `GlassCard` with top-left status-tinted light, `FlotillaColors.canvas` + `FlotillaGlassTint.detail` on the board surface.

## Verification

Captured on `mixed-statuses`: [Board PNG](captures/mixed-statuses.board.dark.1280x820@1x.mac.png) · [Board AX](captures/mixed-statuses.board.dark.1280x820@1x.mac.ax.json).
