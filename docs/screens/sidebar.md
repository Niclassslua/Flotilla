# Flotilla Sidebar Specification

**Source:** `Flotilla/Features/Shell/FleetSidebar.swift` (SessionsSidebar + FleetSessionList components)

## Overview

The sidebar is a persistent, three-tier navigator present in every scope. It enables search, project/session grouping, collapse state, and selection of work items. It sits in the split view's leading column and can be resized via dragging (width constraints in `FlotillaLayoutWidth`).

## Element Tree

```
Sidebar (VStack, full height)
├── Search Bar (HStack, 10px horizontal/top margin)
│   ├── Magnifying glass icon (11pt, secondary text)
│   ├── TextField("Search sessions…")
│   ├── Clear button (xmark.circle.fill, conditional)
│   └── Project collapse menu (list.bullet.indent, conditional, >1 project)
├── Divider (surface-elevated glass, 9pt corner radius)
├── Session List (AppKit List with .sidebar style)
│   ├── Projects Section
│   │   ├── ProjectHeaderRow (selectable, collapsible)
│   │   │   ├── Collapse chevron (10pt, rotates 90° when open)
│   │   │   ├── ProjectMark (20pt icon)
│   │   │   ├── Project name (13pt semibold, truncate middle)
│   │   │   └── Session count badge (10pt, tertiary text)
│   │   └── SessionSidebarRow× (nested, conditional on collapsed state)
│   │       ├── ProviderLogo (13pt, platform-specific icon)
│   │       ├── Title (13pt semibold, ellipsis)
│   │       ├── Status indicator (5pt circle + label)
│   │       ├── Branch name (10pt caption2, truncate middle, conditional)
│   │       ├── Timestamp (10pt monospacedDigit, relative format)
│   │       └── CI badge (conditional, if applicable)
│   ├── General Sessions Section (if any unassigned)
│   │   └── SessionSidebarRow× (same as above)
│   └── Empty state (conditional)
│       └── "No sessions yet" or "No matches"
└── New Session FAB (44pt glass circle, 36pt core + 8pt padding)
    └── Plus icon overlay (14pt bold)
```

## Token References

| Element | Token | Value |
|---------|-------|-------|
| **Sidebar Width** | `FlotillaLayoutWidth.sidebar{Min,Ideal,Max}` | 260, 360, 560 pt |
| **Search container padding** | `small` / `.horizontal` | 8pt / 10pt left+right |
| **Search container padding** | `small` / `.vertical` | 6pt top+bottom |
| **Search icon size** | system | 11pt |
| **Search field font** | `FlotillaTypography.caption` | 11pt regular |
| **Project header padding** | `medium` / both | 10pt horizontal, 11pt vertical |
| **Project header icon (chevron)** | system | 9pt bold |
| **Project header icon (mark)** | Frame | 20×20 pt |
| **Project header name font** | system | 13pt semibold |
| **Project count badge font** | system | 10pt medium |
| **Session row padding** | `medium`/`xSmall` | 12pt horizontal, 1pt vertical |
| **Session row vertical gap** | `xSmall` | 1pt between rows |
| **Session row inner spacing** | `xSmall` | 3pt between metadata lines |
| **Provider logo frame** | system | 13×13 pt |
| **Session title font** | system | 13pt semibold |
| **Session metadata font (line 1)** | system | 10pt medium |
| **Session metadata font (line 2)** | system | 10pt medium |
| **Status indicator circle** | system | 5×5 pt |
| **Status label font** | system | 10pt medium |
| **FAB frame (hit target)** | system | 44×44 pt |
| **FAB core (glass circle)** | system | 36×36 pt |
| **FAB plus icon** | system | 14pt bold |
| **New Session FAB margin** | `small` bottom+leading | 10pt both |

## Color & Styling

### Surface
- **Sidebar background:** `FlotillaColors.sidebar` (dynamic dark/light)
- **Glass tint opacity:** `FlotillaGlassTint.sidebar` (0.42)
- **Stable tint opacity:** 0.12 (glass-off fallback)
- **Search bar background:** `surfaceElevated.opacity(0.35)` with 9pt corner radius
- **Glass material:** `.regular` with sidebar tint

### Selection & States
- **Selected row background:** `SidebarSelectionFill.color(appearsActive:)` = `surfaceElevated` (active) or `surfaceElevated.opacity(0.55)` (inactive)
- **Hover row background:** `textPrimary.opacity(0.07)`
- **Selection corner radius:** 7pt
- **Selection horizontal padding:** 6pt, vertical padding: 3pt

### Text Colors
| Element | Color | Opacity |
|---------|-------|---------|
| Magnifying glass icon | `textSecondary` | — |
| Clear/collapse menu icons | `textSecondary` | — |
| Project name (always) | `textPrimary` | — |
| Project count badge | `textTertiary` | — |
| Collapse chevron | `textTertiary` | — |
| Session title | `textPrimary` | — |
| Provider + branch + timestamp | `textTertiary` (not selected) | — |
| Provider + branch + timestamp | `textSecondary` (selected) | — |
| Status label | `statusColor` (dynamic) | — |

### Status Colors (from `StatusPresentation`)
- **Working:** `statusWorking` (teal/signal)
- **Waiting for Input:** `statusWaitingForInput` (orange)
- **Ready for Review:** `statusReady` (cyan)
- **Crashed:** `statusCrashed` (red)
- **Idle/None:** `statusIdle` (muted)

### Grid Membership Overlay (conditional, when grid is active)
- **Border:** `accent.opacity(0.8)`, lineWidth 1.5pt, 7pt corner radius
- **Checkmark badge:** `accent`, 11pt bold, background ring in `sidebar`
- **Badge position:** top-trailing, inset -5pt top / 4pt trailing

## Keyboard & Focus

### Search Activation
- **Trigger:** ⌘F (Mac-standard find)
- **Effect:** Focus enters search field, cursor visible, existing text selected
- **Return key:** Applies filter, focus moves to first match (if any)
- **Escape:** Clears text, focus stays in search field (second press exits)

### Navigation
- **Arrow up/down:** Cycle through visible rows in list (AppKit native)
- **Return:** Open selected session (double-click equivalent)
- **Delete/Backspace:** Delete single selected session (swipe also available)
- **⌘ + A:** Select all visible rows (multi-select)
- **⌘/Shift-click:** Range-select rows (AppKit native table behavior)

### Collapse/Expand
- **Click chevron:** Toggle project collapse state (does not select row)
- **⌘E:** Expand all (button in collapse menu)
- **⌘Shift-E:** Collapse all (button in collapse menu, >1 project only)

## States

### Empty State
- **Condition:** No sessions created yet, or search matches nothing
- **Layout:** Centered gray text in list area
- **Copy:**
  - "No sessions yet" (empty sidebar)
  - "No matches" (search yielded no results)

### Search Inactive
- **Condition:** `searchText.isEmpty` after trimming
- **Display:** All projects (expanded/collapsed per state) + General section
- **Clear button:** Hidden

### Search Active
- **Condition:** Non-empty `searchText` after trimming
- **Display:** Filtered projects + matching sessions + matching general sessions
- **Rules:**
  - Project shown if name matches OR any session matches
  - If project shown by session match only, collapse state ignored; sessions listed
  - General sessions shown only if they match query
- **Clear button:** Visible (xmark.circle.fill)

### Project Collapsed
- **Condition:** Project ID in `collapsedProjects` set
- **Chevron:** Rotated 0° (pointing right)
- **Sessions:** Hidden
- **Persistence:** `UserDefaults` key `"sidebar.collapsedProjects"` as UUID strings

### Project Expanded
- **Condition:** Project ID not in `collapsedProjects`
- **Chevron:** Rotated 90° (pointing down)
- **Sessions:** Visible, nested below header
- **Persistence:** Absent from defaults = expanded (default for new projects)

### Row Hover
- **Background:** `textPrimary.opacity(0.07)`, 7pt corner radius
- **Duration:** 100ms ease-out animation
- **Cursor:** Pointer

### Row Selected (via List multi-select)
- **Background:** `SidebarSelectionFill.color(appearsActive:)`
- **Text color shift:** Selected rows upgrade secondary/tertiary text to `textSecondary`
- **Persistence:** None (session state, not persisted)

### Grid Membership Marked (when grid visible)
- **Border:** Accent color, 1.5pt stroke, 7pt radius
- **Badge:** Checkmark circle (11pt, `accent` color), top-trailing corner with ring behind
- **Click behavior:** Toggle membership (single-click); double-click opens session
- **Accessibility:** `.accessibilityLabel` includes "in grid"

## Truncation & Overflow

### Project Name
- **Max width:** `maxWidth: .infinity`
- **Line limit:** 1
- **Truncation:** `.middle` (shows start + "…" + end of long names)
- **Measurement:** 13pt semibold SF Pro Display

### Branch Name (in session metadata)
- **Max width:** Bounded by row content
- **Line limit:** 1
- **Truncation:** `.middle`
- **Fallback:** Empty if no worktree
- **Display:** Calls `BranchNaming.displayName(for:)` to shorten `feature/foo-bar` → `foo-bar`, etc.

### Session Title
- **Max width:** Bounded by row content
- **Line limit:** 1
- **Font:** 13pt semibold
- **Truncation:** Default end-truncate

### Timestamp (last active)
- **Format:** Relative (e.g., "5m", "2h", "1d", "now")
- **Computation:** `compactTimestamp(for:)` function
  - 0–90 sec → "now"
  - 90 sec–1 hr → "Xm" (minutes)
  - 1–24 hr → "Xh" (hours)
  - 24+ hr → "Xd" (days)
- **Font:** 10pt monospacedDigit

## Interaction Contracts

### Selection & Opening
- **Single-click:** Select row (AppKit list behavior)
- **Double-click (grid active):** Open session (overrides toggle)
- **Context menu "Open Session":** Programmatic open
- **Return key (selected):** Open session

### Context Menu (right-click)
- "New Session from Issue…" (conditional, if `gh` available + project context)
- "Change Icon & Color…" (project row only)
- "Accent Color" submenu with presets
- "Remove Icon" (conditional, if icon set)
- "Reveal in Finder"
- Divider
- For sessions:
  - "Open Session"
  - "Add to Grid" / "Remove from Grid" (conditional, grid active)
  - "Restart Session"
  - "Reveal in Finder"
  - "Copy Path"
  - "Copy Branch" (conditional, if worktree)
  - Divider
  - "Delete Session…" (destructive role)

### Swipe Gesture
- **Direction:** Trailing (right to left on row)
- **Action:** Delete session confirmation
- **Accessibility ID:** `"SessionRow-<title>-SwipeDelete"`

### Tooltip (hover help)
- **Content:** Branch name + worktree path (abbreviated with ~)
- **Trigger:** Hover over session row
- **Example:** `"develop\n~/Projects/flotilla/worktree-1"`

## Accessibility

### Identifiers
- **Sidebar list:** `AXID.sidebarList` ("SidebarList")
- **Search field:** `AXID.sidebarSearch` ("Sidebar.SearchField")
- **Project collapse toggle:** `AXID.sidebarProjectCollapseToggle(name)` (e.g., "Sidebar.CollapseToggle.MyProject")
- **Project row:** `AXID.sidebarProjectRow + project.name` (e.g., "Sidebar.ProjectRow.MyProject")
- **Session row:** `AXID.sessionRow(title)` (e.g., "Session-My Session")
- **Session status indicator:** `"SessionRow-<title>-Status"`
- **New Session FAB:** `"NewSessionButton"`
- **Collapse all:** `AXID.sidebarCollapseAllProjects`
- **Expand all:** `AXID.sidebarExpandAllProjects`

### Labels & Hints
- **Search field:** Placeholder "Search sessions…"
- **Collapse chevron:** `"Expand <ProjectName>"` / `"Collapse <ProjectName>"`
- **New Session button:** `"New Session"` label, help text "Create new session (⌘N)"
- **Session row (grid active):** `"<Title>, in grid"` (accessibility label includes membership status)
- **Status indicator:** Read aloud via `.accessibilityLabel(StatusPresentation.label(...))`

### Element Hierarchy
- Sidebar list suppresses AppKit's native selection highlight (via `ListSelectionHighlightSuppressor`)
- Rows draw their own selection chrome with 7pt corners and controlled opacity
- Rows use `.accessibilityElement(children: .contain)` to prevent checkbox/badge from becoming standalone elements

## Platform Notes

### macOS Specifics
- **List style:** `.sidebar` (AppKit NSTableView with sourceList appearance)
- **Selection:** Native multi-select via `Set<SidebarItem>`
- **Modifier keys:** ⌘-click, Shift-click for multi-select (handled by AppKit automatically)
- **Platform color:** `NSColor` with dynamic appearance (dark/light)

### Font Stack
- **Primary font:** SF Pro Display (system default, matched via size + weight)
- **Monospaced:** System monospaced (for timestamps, branch names)
- **No custom fonts**

## L0 Inventory References

- **Search filter logic:** `AppStore.sidebarFilter(matching:)` (L0-SWIFT-INVENTORY.md § 2, lines 405–442)
- **Collapse state persistence:** `SidebarProjectCollapseState` (L0-SWIFT-INVENTORY.md § 2, lines 309–320)
- **Session row interaction:** Lines 290–602 (multi-select, grid membership, swipe delete)
- **Selection model:** `SidebarItem` enum (`.project(UUID)` or `.session(UUID)`)
