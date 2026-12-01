# Flotilla L0 — Swift MVP Inventory

This document inventories every rule and decision in the core MVP components, with file paths and line numbers, to establish a reference for L1 Rust implementation.

---

## 1. FleetAttention — Oldest-first grouping + "needs you" rule

**File:** `/Flotilla/App/FleetAttention.swift`

### Fleet Categorization Rules

- **Line 19–33:** Constructor computes four session groups from a flat list:
  - Input: flat `sessions` array + optional `ciFailing` set
  - Processing:
    - Sort all sessions oldest-first (line 22): `sessions.sorted { Self.since($0) < Self.since($1) }`
    - `since()` rule (line 42–44): Use `statusChangedAt ?? lastActiveAt` as the age key
    - Classify sessions into mutually-exclusive groups (line 26–32):
      - **waiting** (line 26): `.waitingForInput` OR in `ciFailing`
      - **readyForReview** (line 30): `.readyForReview` AND NOT in `waiting`
      - **crashed** (line 31): `.crashed` AND NOT in `waiting`
      - **working** (line 32): `.working` AND NOT in `waiting`
  - **Key invariant (line 24–25):** A session appears in only one group, with priority: Waiting > Review > Crashed > Working

- **Line 14:** `ciFailing: Set<UUID>` tracks which waiting sessions are blocked by CI, not agent (subset of `waiting`)

### Dock Badge Rule

- **Line 38–40:** `dockBadgeLabel` is only computed from `waiting.count`
  - Rule: Only sessions blocked on user action count (not Review or Crashed, which can wait indefinitely)
  - Returns `nil` (no badge) if `waiting` is empty; otherwise `String(waiting.count)`

### DockBadgeController — Badge Persistence

- **Line 51–84:** Runs outside any window; keeps badge in sync via observation tracking
- **Line 70–83:** `update()` method:
  - If enabled, compute fresh `FleetAttention` and extract `dockBadgeLabel`
  - Only apply label if it differs from last applied (line 80–82)
  - Uses `withObservationTracking` to re-run on changes (line 75–79)

---

## 2. FleetSidebar (Sessions Navigator) — Search + project grouping + collapse state

**Files:**
- `/Flotilla/Features/Shell/FleetSidebar.swift` (main UI, 663 lines)
- Search filter logic: `AppStore.sidebarFilter()` (lines 405–442)
- Collapse persistence: `SidebarProjectCollapseState` (lines 309–320)

### Navigator Architecture (Line 5–11)

Three-tier list structure:
1. Search field (top)
2. Projects with sessions nested, collapsible
3. Unassigned ("General") sessions

### Search Filter Rules (Lines 405–442)

- **Input:** Raw query string + current sessions + projects
- **Processing:**
  - Trim whitespace (line 407); empty query shows all sessions grouped by project (lines 408–413)
  - Non-empty query (line 415–442):
    - Find projects matching by name (line 415): `projects.filter { $0.name.localizedCaseInsensitiveContains(query) }`
    - Find sessions matching title, goal, or branch (line 418–422): `localizedCaseInsensitiveContains(query)`
    - Build `sessionsByProject` dict: include all matches + all sessions under matching projects (line 424–432)
    - Return only projects that have matching sessions; include general sessions (line 434–441)
- **Output:** `SidebarFilterResult` with filtered projects, sessions-by-project dict, general sessions

### Project Collapse State (Lines 309–320)

- **Storage:** `UserDefaults` key `"sidebar.collapsedProjects"` as array of UUID strings
- **Rule:** Absent UUID = expanded; persisted on change (line 303)
- **Line 90:** Loaded on sidebar appear

### Session Row Selection & Interaction (Lines 290–602)

- **Line 174–259:** List uses native multi-select via `List(selection: $selection)`
- **Line 549–553:** Double-click opens session when grid is active; single-click handled by grid's toggle or open in sidebar (line 549–553)
- **Line 560–563:** Swipe-to-delete enabled
- **Line 265–268:** Delete/Backspace command wired to delete single selected session

### Grid Membership Control (Lines 382–392)

- When grid is active, row draws optional checkmark border overlay (line 512–531)
- Clicking row toggles membership (not selection) while grid is up (line 549–554)
- Membership stored externally to sidebar

---

## 3. StatusPresentation — Label, glyph, color per status and waiting reason

**File:** `/Packages/DesignSystem/Sources/DesignSystem/StatusPresentation.swift` (75 lines)

### Color Mapping (Lines 11–19)

Hardcoded switch on `SessionStatus?`:
- `.working` → `FlotillaColors.statusWorking`
- `.waitingForInput` → `FlotillaColors.statusWaitingForInput`
- `.readyForReview` → `FlotillaColors.statusReady`
- `.crashed` → `FlotillaColors.statusCrashed`
- `nil` → `FlotillaColors.statusIdle`

### Label Mapping (Lines 21–38)

Switch on `SessionStatus?` with sub-switch on optional `SessionWaitingReason`:
- `.working` → `"Working"`
- `.waitingForInput`:
  - `.permission` → `"Needs Permission"`
  - `.question` → `"Needs Answer"`
  - `.planApproval` → `"Plan Ready"`
  - `nil` → `"Waiting for Input"`
- `.readyForReview` → `"Ready for Review"`
- `.crashed` → `"Crashed"`
- `nil` → `"Unstarted"`

### Glyph Mapping (Lines 40–57)

SF Symbol names keyed by status + waiting reason:
- `.working` → `"gearshape.2"`
- `.waitingForInput`:
  - `.permission` → `"lock.open"`
  - `.question` → `"questionmark.bubble"`
  - `.planApproval` → `"list.clipboard"`
  - `nil` → `"exclamationmark.circle"`
- `.readyForReview` → `"checkmark.circle"`
- `.crashed` → `"xmark.octagon"`
- `nil` → `"circle.dotted"`

### Compact Label (Lines 61–68)

Lowercase technical labels for dense surfaces:
- `.working` → `"working"`, `.waitingForInput` → `"waiting"`, `.readyForReview` → `"review"`, `.crashed` → `"crashed"`

### Attention Order (Line 73)

Hardcoded array `[.waitingForInput, .working, .readyForReview, .crashed]` — drives legend and sidebar composition bar display.

---

## 4. DiffStatStore — Ref-counted per-session polling at 8s intervals

**File:** `/Flotilla/Features/Diff/DiffStatStore.swift` (78 lines)

### Ref-Counting Lifecycle (Lines 26–54)

- **watch(sessionID, repoPath)** (line 26–31):
  - Increment watcher count (line 28)
  - If first watcher, start polling task (line 30)
- **setRepoPath(path, sessionID)** (line 35–41):
  - If watched and path changed, cancel task and restart with new path (line 37–40)
- **unwatch(sessionID)** (line 43–54):
  - Decrement count
  - If last watcher, cancel task, clear entry (line 50–52)

### Polling Task (Lines 56–70)

- **Line 59–61:** Skip repeated polling under UI testing (check `ProcessInfo.processInfo.environment["UI_TESTING"]`)
- **Line 62–69:** Loop until cancelled:
  - Call `refresh()` immediately (line 63)
  - If not UI testing, sleep 8 seconds (line 65)
  - Re-poll (line 67)

### Refresh Implementation (Lines 72–77)

- Call `gitService.diffStat(at: repoPath)` (line 74)
- Measure elapsed time and log to PerfLog (line 75–76)

### Hardcoded Values

- Poll interval: **8 seconds** (line 65)
- UI testing disables repeated polling

---

## 5. SessionDraft — Session defaults, project/issue coupling, branch and mode rules

**File:** `/Flotilla/Features/CreateSession/SessionDraft.swift` (303 lines)

### Initialization & Defaults (Lines 18–72)

- **Line 19–42:** Observable properties:
  - `goal: String` — user objective
  - `projectChoice: ProjectChoice` — selected project
  - `linkedIssue: IssueLink?` — GitHub issue link
  - `agent: AgentKind` — selected agent
  - `model: String` — model override (optional)
  - `effort: AgentEffort = .medium` — default effort level
  - `initialMode: SessionMode = .act` — `.act` or `.plan`
  - `createWorktree: Bool` — worktree creation preference
  - `attachments: [SessionAttachment]` — images/files

- **Line 68–72:** Constructor:
  - Set `agent` to first enabled agent if default not available (line 69)
  - Respect `createWorktreeByDefault` (line 70)
  - Carry `fetchBeforeCreatingWorktree` flag (line 71)

### Project/Issue Coupling (Lines 19–27, 118–138)

- **didSet on projectChoice** (line 22–26):
  - If issue linked and project folder changed, clear issue (line 24)
- **apply(issue:)** (line 125–131):
  - Save goal before issue if first link (line 127)
  - Build goal text: `"#<n> <title>\n\n<body>\n\nThis is GitHub issue …"` (line 141–148)
- **clearIssue()** (line 133–138):
  - Restore goal from before link or empty string (line 136)

### Worktree Computation (Lines 79–83)

- **supportsWorktree** (line 79): `!projectChoice.isGeneral`
- **effectiveCheckoutMode** (line 81–83): `.newWorktree` if `createWorktree && supportsWorktree`, else `.mainCheckout`

### Mode Synchronization (Lines 221–225)

- **syncModeFromGoal()** (line 221–225):
  - If goal starts with `"/plan"`, set `initialMode = .plan` (line 223)
  - Never auto-demote; user must switch back manually

### Goal Processing (Lines 260–270)

- **effectiveGoal** (line 261–270):
  - Strip leading `"/plan "` prefix (6 chars) or bare `"/plan"` (line 263–268)
  - Used at launch time; in-field display preserves the prefix (line 237–240)

### Launch Validation (Lines 85–88)

- **canLaunch** (line 85–88):
  - If `requiresGoal` (home composer), need non-empty effective goal OR attachments
  - Otherwise can always launch (modal allows empty goal)

### Project Selection Rules (Lines 154–175)

- **choices** (line 154–161): Array `[.general] + recentChoices() + [current if custom]`
- **filteredChoices(query)** (line 163–165): Filter by name/path match
- **filteredChoices(query, restingLimit)** (line 171–175):
  - Non-empty query: return all matches
  - Empty: return first N choices (home dashboard only shows top N to save space)

---

## 6. DesignSystem — Colors, typography, elevation, motion, spacing, layout widths

**Files:**
- `/Packages/DesignSystem/Sources/DesignSystem/DesignSystem.swift` — colors, spacing, radii, state opacity, layout widths (569 lines)
- `/Packages/DesignSystem/Sources/DesignSystem/FlotillaTypography.swift` — font sizes, tracking, weight (49 lines)
- `/Packages/DesignSystem/Sources/DesignSystem/FlotillaElevation.swift` — shadow parameters (34 lines)
- `/Packages/DesignSystem/Sources/DesignSystem/FlotillaMotion.swift` — animation curves and durations (64 lines)

### Colors — Surface Tokens (Lines 150–174, DesignSystem.swift)

All use `dynamic(dark:, light:)` helper for appearance switching:

| Name | Dark RGB | Light RGB | Purpose |
|------|----------|-----------|---------|
| `canvas` | (10, 10, 12) | (250, 250, 252) | Main background |
| `sidebar` | (18, 18, 22) | (242, 242, 247) | Sidebar column |
| `surface` | (22, 22, 26) | (255, 255, 255) | Panel cards |
| `surfaceElevated` | (30, 30, 35) | (245, 245, 250) | Elevated UI |
| `terminalCanvas` | (10, 10, 12) | (28, 28, 30) | Terminal background |

### Colors — Content (Lines 177–190)

| Name | Dark | Light | Opacity |
|------|------|-------|---------|
| `textPrimary` | White | Black | 1.0 |
| `textSecondary` | White | Black | 0.72 / 0.68 |
| `textTertiary` | White | Black | 0.44 / 0.4 |

### Colors — Status (Lines 215–243)

| Status | Dark RGB | Light RGB |
|--------|----------|-----------|
| `statusWorking` (teal) | (0.19, 0.78, 0.64) | (0.14, 0.62, 0.5) |
| `statusIdle` (muted) | White @ 0.44 | Black @ 0.4 |
| `statusWaitingForInput` (orange) | (1.0, 0.58, 0.0) | (0.85, 0.45, 0.0) |
| `statusReady` (cyan) | (0.26, 0.72, 0.92) | (0.0, 0.5, 0.8) |
| `statusCrashed` (red) | (1.0, 0.27, 0.23) | (0.85, 0.18, 0.14) |

### Colors — Diff (Lines 277–301)

- `diffAdded` (green), `chartAdded` (bright always)
- `diffRemoved` (red), `chartRemoved` (bright always)
- Surface variants at 0.12 opacity (dark) or 0.1 (light)

### Spacing Scale (Lines 19–26)

| Token | Value |
|-------|-------|
| `xSmall` | 4 |
| `small` | 8 |
| `medium` | 12 |
| `large` | 16 |
| `xLarge` | 24 |
| `xxLarge` | 32 |

### Corner Radii (Lines 28–33)

| Token | Value |
|-------|-------|
| `control` | 6 |
| `card` | 10 |
| `panel` | 14 |
| `modal` | 16 |

### Border Width (Lines 36–41)

| Token | Value |
|-------|-------|
| `hairline` | 0.5 |
| `thin` | 1 |
| `medium` | 1.5 |
| `thick` | 2 |

### Icon Sizes (Lines 44–51)

Values: 10, 12, 16, 20, 24, 32 (xSmall through xxLarge)

### Control Heights (Lines 54–60)

| Token | Value |
|-------|-------|
| `xSmall` | 20 |
| `small` | 28 |
| `medium` | 36 |
| `large` | 44 |
| `xLarge` | 56 |

### Layout Widths (Lines 63–125)

Measured values for sidebar and detail column layout:

| Token | Value | Purpose |
|-------|-------|---------|
| `sidebarMin` | 260 | Compact sidebar |
| `sidebarIdeal` | 360 | Default sidebar |
| `sidebarMax` | 560 | Max sidebar |
| `toolRailWidth` | 56 | Icon-only project rail |
| `toolRailLabeledWidth` | 72 | Labeled project rail |
| `inspectorMin` | 280 | Min inspector column |
| `inspectorIdeal` | 360 | Default inspector |
| `inspectorMax` | 480 | Max inspector |
| `contentMax` | 920 | Max content width |
| `projectContextWidth` | 344 | Fixed context rail |
| `detailMin` | 750 + projectContextWidth | Minimum detail + rail |
| `detailIdeal` | computed | Ideal detail width |
| `windowMin` | sidebarMax + toolRailLabeledWidth + detailMin | Minimum window width |
| `windowHeightMin` | 640 | Minimum window height |

### State Opacity (Lines 128–134)

| Token | Value | Use |
|-------|-------|-----|
| `hover` | 0.08 | Hover overlay |
| `press` | 0.12 | Pressed state |
| `selected` | 0.16 | Selection fill |
| `disabled` | 0.4 | Disabled content |
| `focus` | 0.2 | Focus indicator |

### Glass Tint Opacities (Lines 307–318)

- `detail`: 0.24 (workspace canvas)
- `sidebar`: 0.42 (navigator column)
- `terminal`: 0.48 (terminal tiles)
- `elevated`: 0.34 (cards, overlays)
- `inspector`: 0.55 (docked panels)

### Typography — Sizes & Weights (FlotillaTypography.swift, Lines 3–28)

| Style | Size | Weight | Used For |
|-------|------|--------|----------|
| `display` | 28 | semibold | — |
| `title` | 22 | semibold | — |
| `headline` | 17 | semibold | Headings |
| `body` | 14 | regular | Main text |
| `callout` | 13 | regular | Secondary text |
| `caption` | 12 | regular | Small labels |
| `caption2` | 11 | regular | Smaller labels |
| `caption3` | 10 | regular | Tiny labels |

### Typography — Tracking (Lines 13–19)

Letter spacing values:
- `tight`: -0.3
- `normal`: 0
- `loose`: 0.5
- `loose2`: 0.7
- `loose3`: 0.9

### Typography — Weights (Lines 21–27)

Exposed font weight enum: light, regular, medium, semibold, bold

### Elevation / Shadow (FlotillaElevation.swift, Lines 3–34)

Three levels of drop shadows:

| Level | Y Offset | Blur Radius | Opacity |
|-------|----------|-------------|---------|
| `level1` | 2 | 4 | 0.08 |
| `level2` | 4 | 8 | 0.12 |
| `level3` | 10 | 22 | 0.16 |

### Motion / Animation (FlotillaMotion.swift, Lines 7–11)

| Preset | Duration | Curve |
|--------|----------|-------|
| `fast` | 0.15s | easeOut(0.15) |
| `normal` | 0.22s | easeInOut(0.22) |
| `slow` | 0.35s | easeInOut(0.35) |
| `snappy` | 0.22s | snappy(0.22) |
| `spring` | 0.4s | spring(response: 0.4, dampingFraction: 0.85) |

### Reduce Motion Support (Lines 29–44)

Custom environment key `flotillaReduceMotion` — animations conditional on `!reduceMotion`.

---

## 7. TerminalController — Font stack, size, palette, theme

**File:** `/Packages/TerminalKit/Sources/TerminalKit/TerminalController.swift` (841 lines)

### Theme Configuration (Lines 561–598)

**Font Stack (Lines 567–580):**
Fallback chain:
1. `"JetBrainsMono Nerd Font Mono"`
2. `"MesloLGS Nerd Font Mono"`
3. `"FiraCode Nerd Font Mono"`
4. `"Hack Nerd Font Mono"`
5. `"Symbols Nerd Font Mono"`
6. `"JetBrains Mono"`
7. `"Fira Code"`
8. `"Menlo"`
9. System monospace fallback

Default font size: **14 pt** (line 50 init default)

### Color Palette — Dark Mode (Lines 600–617)

16-color ANSI palette (8 normal + 8 bright):

```
Index | Hex Colors | Name
------|------------|------------------
0     | 32 32 3A   | Black
1     | F8 71 71   | Red
2     | 34 D3 99   | Green
3     | FB BF 24   | Yellow
4     | 60 A5 FA   | Blue
5     | E8 79 F9   | Magenta
6     | 22 D3 EE   | Cyan
7     | B9 B9 C3   | White

8-15 (Bright): Same hues as 1-7 (brighter intensity), plus bright black (73 73 7E)
```

### Color Palette — Light Mode (Lines 621–638)

Same hues as dark, darkened for contrast on light background:

```
Index | Hex Colors | Hue-Adjusted Name
------|------------|------------------
0     | 1F 1F 26   | Black
1     | DC 26 26   | Red (darkened)
2     | 05 96 69   | Green (darkened)
3     | B4 53 09   | Yellow (darkened)
4     | 25 63 EB   | Blue (darkened)
5     | C0 26 D3   | Magenta (darkened)
6     | 08 91 B2   | Cyan (darkened)
7     | 6B 6B 76   | White → Gray
```

### Terminal Colors (Lines 582–598)

Applied in `configureXirpAppearance()`:

| Setting | Dark | Light | Notes |
|---------|------|-------|-------|
| `nativeBackgroundColor` | fotillaTerminalDark | flotillaTerminalLight | Opacity: max(0.05, min(backgroundOpacity, 0.9)) |
| `nativeForegroundColor` | (245, 245, 248) | (31, 31, 38) | — |
| `caretColor` | Same as foreground | Same as foreground | — |
| `selectedTextBackgroundColor` (dark) | (50, 50, 58) | (200, 211, 230) | — |
| `selectedTextForegroundColor` | Same as nativeForeground | Same as nativeForeground | — |

### Appearance Detection (Line 582)

- Use `terminalView.effectiveAppearance.isFlotillaLight` to determine light vs dark mode

### Configuration Defaults (Lines 479–502)

Preferences applied to all renderers via `applyPreferences()`:

| Setting | Default |
|---------|---------|
| `fontSize` | 14.0 |
| `optionAsMetaKey` | true |
| `scrollSensitivity` | 1.0 |
| `gpuRendering` | false |
| `backgroundOpacity` | 0.42 |
| `scrollerStyle` | .overlay |
| `useBrightColors` | true |
| `cursorStyle` | .steadyBlock |

### Terminal Initialization (Lines 523–527)

- Scrollback: 0 (SwiftTerm storage disabled; Flotilla persists separately)
- Cursor: steady block (not blinking)

### PTY Size Constraints (Lines 87–88)

Minimum viable dimensions:
- Columns: **20**
- Rows: **5**

### Replay Buffer (Lines 90–91)

- Maximum: **2 MB**
- Trim slack: **256 KB** (trims when exceeding max + slack)

### Output Coalescing (Lines 672–707)

- All PTY reads buffered until main-actor turn
- Single flush per turn regardless of read count
- No output is lost (stream drain on process exit)

### Accessibility Publishing (Lines 732–749)

- Debounced at 400ms (line 713)
- Published per renderer only if mounted (`window != nil`)
- Skipped if text unchanged since last publish

### Connection Reset (Line 98)

On new PTY client, send escape sequence to reset margins:
```
\x18\x1B[?69l\x1B[?6l\x1B[r
```

---

## Migration Notes for L1 Rust Implementation

### Components Moving to Rust

1. **FleetAttention** → `present/fleet.rs`
   - Sorting and grouping logic (oldest-first, mutually-exclusive categories)
   - CI-failing detection
   - Dock badge counting

2. **SessionDraft** → `present/session_draft.rs`
   - Issue coupling
   - Mode auto-sync from goal
   - Worktree mode computation

3. **StatusPresentation** → `present/status.rs`
   - Hardcoded mappings (status → color/label/glyph)
   - Waiting reason sub-labels

4. **DiffStatStore** → `service/diff_stat.rs`
   - Ref-counted polling loop
   - 8-second interval and UI-testing skip

5. **SidebarFilter** → `present/sidebar.rs`
   - Query matching logic
   - Project/session grouping

### Design System (Remains in Swift for now)

Color, typography, spacing, elevation, motion values are **design tokens** that should be:
- Published as a JSON/TOML constants file readable by Rust
- Kept synchronized between Swift and Rust implementations
- Never hardcoded in feature logic

**Key dependencies for Rust:**
- Status colors (DesignSystem.swift:215–243)
- Spacing values (DesignSystem.swift:19–26)
- Typography sizes (FlotillaTypography.swift:3–11)
- Motion durations (FlotillaMotion.swift:7–11)
- Terminal palette (TerminalController.swift:600–638)

### Linux Assumptions to Verify

1. **Terminal font stack:** Nerd Font fonts may not exist on all Linux distros; needs fallback strategy
2. **Appearance detection:** `effectiveAppearance.isFlotillaLight` has no AppKit equivalent; use environment variable or GTK theme
3. **Color blending:** Dark/light mode switching via `dynamic(dark:, light:)` requires cross-platform abstraction
4. **Window chrome:** Glass effects (Liquid Glass) are macOS 26 only; Linux needs opaque surface fallback
5. **Layout widths:** Sidebar and inspector min/ideal/max may need adjustment for typical Linux window managers
6. **Motion:** Reduce motion flag on Linux uses `prefers-reduced-motion` media query or accessibility setting

### Hardcoded Values Summary

| Component | Value | Line | Destination |
|-----------|-------|------|-------------|
| DiffStatStore | 8s poll interval | 65 | Config or constant |
| TerminalController | 14pt font size | 50 | SettingsKit |
| TerminalController | 0.42 bg opacity | 54 | SettingsKit |
| DiffStatStore | UI_TESTING env var | 61 | Feature flag |
| Session | "/plan" mode trigger | SessionDraft:222 | Mode enum or hint syntax |
| Sidebar | 1 col collapse state storage | 310 | Persistence layer |
| FleetAttention | waiting only on dock badge | 38–39 | Config or constant |

---

## References & Dependencies

- **SessionKit:** Defines `Session`, `SessionStatus`, `SessionWaitingReason`, `AgentKind`, `AgentEffort`, `SessionMode`
- **GitKit:** `GitServiceProtocol.diffStat()` returns `GitDiffStat`
- **SettingsKit:** `AppSettings`, `SettingsStoring`
- **ProcessKit:** `PTYProcessProtocol`, `PTYSize`
- **DesignSystem:** Exported to iOS companion; must remain synchronized
- **SwiftTerm:** Terminal emulator; Linux port would need equivalent (e.g., WezTerm embed or VT100 parser)
