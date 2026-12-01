# Diff-Stat Badge Specification

## Overview

The Diff-Stat Badge is a **compact line-count indicator** that displays the number of lines added (green) and removed (red) in the current session's working tree. It appears in session rows, session cards, and diff panels. The badge polls the git repository at **8-second intervals** to reflect recent changes and renders nothing when the tree is clean.

**Files:**
- Component: `Flotilla/Features/Diff/DiffStatBadge.swift`
- Store: `Flotilla/Features/Diff/DiffStatStore.swift`
- Integration: `Flotilla/Features/Diff/SessionDiffStatView.swift`

**Used in:** Session rows, session cards, diff panel header, file browser

---

## Badge Layout

### Container

| Property | Value | Notes |
|----------|-------|-------|
| **Shape** | Horizontal flex stack | No container border; two columns side-by-side |
| **Spacing (between columns)** | 4 pt | FlotillaSpacing.xSmall |
| **Background** | None (transparent) | Background applies per column only |
| **Padding** | Per column; see below | No outer padding on container |
| **Alignment** | Vertical center | Numbers align to baseline |

### Addition Column (Green)

| Property | Value | Notes |
|----------|-------|-------|
| **Text** | `"+<number>"` | Plus sign (not `+`, plain `+`) |
| **Font size** | 11 pt (chips style) or 10 pt (plain style) | Weight: semibold |
| **Color** | Diff added (green) | statusWorking color in dark mode |
| **Background (chips)** | Diff added @ 16% opacity (dark) / 10% (light) | Capsule with padding |
| **Background (plain)** | None | Text only |
| **Padding (chips)** | 6 pt H, 2.5 pt V | Chip style |
| **Padding (plain)** | 0 pt | No padding |
| **Border radius (chips)** | 6 pt (continuous) | Automatic capsule |
| **Border radius (plain)** | 0 pt | N/A |

### Removal Column (Red)

| Property | Value | Notes |
|----------|-------|-------|
| **Text** | `"−<number>"` | Minus/em-dash (Unicode U+2212, not hyphen) |
| **Font size** | 11 pt (chips) or 10 pt (plain) | Weight: semibold |
| **Color** | Diff removed (red) | statusCrashed color in dark mode |
| **Background (chips)** | Diff removed @ 16% opacity (dark) / 10% (light) | Capsule with padding |
| **Background (plain)** | None | Text only |
| **Padding (chips)** | 6 pt H, 2.5 pt V | Chip style |
| **Padding (plain)** | 0 pt | N/A |
| **Border radius (chips)** | 6 pt | Automatic capsule |

### Overall Sizing

| Scenario | Width | Height | Example |
|----------|-------|--------|---------|
| **Empty tree** | 0 pt | 0 pt | (renders nothing; `fixedSize` = true) |
| **Chips style** | ~60–90 pt (variable) | 24 pt | `+127 −4` |
| **Plain style** | ~40–60 pt | 14 pt | `+2 −0` |
| **Large numbers** | ~100 pt | 24 pt | `+1,243 −456` |

---

## Rendering Styles

### Chips Style (Default)

**Used in:** Session cards, detail panels, prominent placements

```
┌───────────┬───────────┐
│ ✓ +127    │ ✗ −4      │
└───────────┴───────────┘
```

| Feature | Implementation |
|---------|-----------------|
| Background | Color @ 16% opacity in dark mode, 10% in light |
| Capsule shape | Rounded corners (6 pt radius) |
| Padding | 6 pt H, 2.5 pt V |
| Spacing | 4 pt between columns |
| Font size | 11 pt semibold monospaced |
| Visibility | Only if additions > 0 OR deletions > 0 |

### Plain Style

**Used in:** Sidebar session rows, tight spaces, breadcrumbs

```
+127 −4
```

| Feature | Implementation |
|---------|-----------------|
| Background | None (text only) |
| Padding | 0 pt |
| Font size | 10 pt semibold monospaced |
| Spacing | 4 pt between columns |
| Visibility | Only if additions > 0 OR deletions > 0 |

---

## Color Palette

### Dark Mode

| Element | RGB | Hex | Token |
|---------|-----|-----|-------|
| **Addition (green)** | (0.2, 0.75, 0.35) | #33BF59 | `diffAdded` |
| **Addition bg @ 16%** | Same @ 16% opacity | #33BF5928 | `diffAdded.opacity(0.16)` |
| **Removal (red)** | (1.0, 0.3, 0.3) | #FF4D4D | `diffRemoved` |
| **Removal bg @ 16%** | Same @ 16% opacity | #FF4D4D28 | `diffRemoved.opacity(0.16)` |

### Light Mode

| Element | RGB | Hex | Token |
|---------|-----|-----|-------|
| **Addition (green)** | (0.15, 0.6, 0.25) | #269A40 | `diffAdded` (darkened) |
| **Addition bg @ 10%** | Same @ 10% opacity | #269A401A | `diffAdded.opacity(0.1)` |
| **Removal (red)** | (0.85, 0.2, 0.2) | #D93333 | `diffRemoved` (darkened) |
| **Removal bg @ 10%** | Same @ 10% opacity | #D933331A | `diffRemoved.opacity(0.1)` |

---

## Data Source & Polling

### DiffStatStore

**File:** `Flotilla/Features/Diff/DiffStatStore.swift`

**Responsibility:** Ref-counted polling loop, one per session, shared across all badge instances

**Properties:**
- Polling interval: **8 seconds** (line 65)
- Ref-counting: watch/unwatch per badge instance
- Last update timestamp: Available for "stale" detection
- UI testing skip: Disable repeated polling if `UI_TESTING=1`

**Interface:**

```swift
protocol DiffStatStore {
    func watch(sessionID: UUID, repoPath: URL)
    func unwatch(sessionID: UUID)
    func setRepoPath(_ path: URL, sessionID: UUID)
    func stat(for sessionID: UUID) -> GitDiffStat?
}

struct GitDiffStat {
    let additions: Int
    let deletions: Int
    let files: Int?        // Optional; may be nil
    let lastUpdated: Date
}
```

**Polling Behavior:**
1. First badge for a session calls `watch(sessionID, repoPath)`
2. Store increments watcher count and starts polling task (if not already running)
3. Task calls `gitService.diffStat(at: repoPath)` immediately, then every 8 seconds
4. Store caches the result; all badges read same value synchronously
5. Last badge calls `unwatch(sessionID)` → decrement count
6. If count reaches zero, cancel task and remove session entry
7. If `repoPath` changes, cancel and restart task with new path

**Stale Detection:**
- Track `lastUpdated` timestamp
- Badge can mark itself "stale" if `now - lastUpdated > 60 seconds`
- Stale badge opacity reduced to 60% (optional visual hint)

---

## SessionDiffStatView Integration

**File:** `Flotilla/Features/Diff/SessionDiffStatView.swift`

The `SessionDiffStatView` wraps `DiffStatBadge` and manages the store lifecycle.

**Lifecycle:**

```swift
struct SessionDiffStatView: View {
    let session: Session
    let diffStatStore: DiffStatStore?
    var style: DiffStatBadge.Style = .chips
    
    var body: some View {
        HStack(spacing: 3) {
            if let stat = diffStatStore?.stat(for: session.id) {
                DiffStatBadge(stat: stat, style: style)
            }
        }
        .onAppear {
            // Start watching
            diffStatStore?.watch(sessionID: session.id, repoPath: repoPath)
        }
        .onChange(of: repoPath) { _, newPath in
            // Update path (restarts polling if changed)
            diffStatStore?.setRepoPath(newPath, sessionID: session.id)
        }
        .onDisappear {
            // Stop watching
            diffStatStore?.unwatch(sessionID: session.id)
        }
    }
}
```

**Key invariant:** `.onAppear` / `.onDisappear` attach to the container (`HStack`), never to a view that may resolve to `EmptyView`. This ensures lifecycle hooks fire even when the badge is empty (tree is clean), preventing deadlock in ref-counting.

---

## Repository Path Resolution

The badge reads diff stats from the session's working directory, with priority:

1. **Worktree path** (if session has worktree): `session.worktree?.worktreePath`
2. **Fallback to working directory** (main checkout or general folder): `session.workingDirectory`

**Workflow:**
- When `repoPath` changes (e.g., user creates a worktree after session starts), call `setRepoPath` to cancel and restart polling
- If path becomes invalid (deleted folder), polling returns error; badge renders nothing

---

## Polling Schedule

### Normal Mode (Not UI Testing)

| Event | Action |
|-------|--------|
| **Badge mounts** | Call `watch()` → start polling immediately |
| **Polling loop** | Refresh every 8 seconds (line 65) |
| **Badge unmounts** | Call `unwatch()` → decrement; if 0, cancel task |
| **Session removed** | Auto-unwatch via `.onDisappear` |

### UI Testing Mode

**When:** `ProcessInfo.processInfo.environment["UI_TESTING"] == "1"`

| Event | Action |
|-------|--------|
| **Loop iteration** | Skip sleep; check for cancellation only |
| **Refresh** | Happens immediately on every loop iteration without 8s delay |
| **Purpose** | Deterministic tests; badge updates instantly |

**Code (line 61):**
```swift
let isUITesting = ProcessInfo.processInfo.environment["UI_TESTING"] != nil
// ... later in loop
if !isUITesting {
    try? await Task.sleep(nanoseconds: 8_000_000_000)  // 8s
}
```

---

## States & Transitions

### Empty Tree (Clean)

**When:** Additions = 0, Deletions = 0

| Property | Value |
|----------|-------|
| **Rendering** | No badge (EmptyView; zero width/height) |
| **Layout impact** | No space consumed; layout unaffected |
| **Accessibility** | Nothing announced |

### Staged Changes Only

**When:** Additions > 0 OR Deletions > 0

**Display:**
```
Chips: ┌───────────┐ ┌───────────┐
       │ ✓ +24     │ │ ✗ −3      │
       └───────────┘ └───────────┘

Plain: +24 −3
```

| Property | Value |
|----------|-------|
| **Color** | Green for additions, red for deletions |
| **Update** | Polled every 8 seconds |
| **Animation** | Numbers crossfade when updated (150 ms) |

### Loading State

**When:** Badge mounted but stat not yet fetched (< 1 second typically)

| Property | Value |
|----------|-------|
| **Rendering** | Skeleton placeholder (optional) or empty |
| **Height** | Reserved (24 pt chips, 14 pt plain) to prevent layout shift |
| **Animation** | Subtle pulse while loading |
| **Fallback** | Show nothing if fetch takes > 2 seconds |

### Error State

**When:** git diff fails or repo path invalid

| Property | Value |
|----------|-------|
| **Rendering** | Nothing (errors are silent) |
| **Fallback** | Badge hidden; no error message shown |
| **Log** | Error logged to PerfLog (DiffStatStore line 75–76) |

### Stale State (Optional)

**When:** Last update > 60 seconds ago (e.g., long-running test)

| Property | Value |
|----------|-------|
| **Rendering** | Badge rendered but dimmed |
| **Opacity** | 60% (instead of 100%) |
| **Tooltip** | "Stats are 2 minutes old; refresh with ⌘R" |

---

## Number Formatting

### Addition Count

| Value | Display | Notes |
|-------|---------|-------|
| 0 | (not shown) | Omit if zero |
| 1–999 | `+42` | Plain number |
| 1000+ | `+1,243` | Comma separator every 3 digits |

### Deletion Count

| Value | Display | Notes |
|-------|---------|-------|
| 0 | (not shown) | Omit if zero |
| 1–999 | `−42` | Em-dash (U+2212), not hyphen |
| 1000+ | `−1,243` | Comma separator |

**Special case:** If only one of (additions, deletions) is zero, still show the other.
- Example: `+127` (deletions = 0, omitted)
- Example: `−4` (additions = 0, omitted)

---

## Interaction & Click Behavior

### Hover State

| Property | Value |
|----------|-------|
| **Background** | Slight highlight (8% overlay on current bg) |
| **Cursor** | `pointer` (clickable region) |
| **Tooltip** | "Click to open diff detail" (future) |

### Click / Selection

**Current (MVP):** Badge is informational only; no click action

**Future:** Click opens diff detail panel (out of scope for L4)

### Keyboard Navigation

| Scenario | Behavior |
|----------|----------|
| **Badge in a row** | Row is focusable; badge not separately focusable |
| **Tab focus on row** | Row label includes "… 24 additions, 3 deletions" |
| **Screen reader** | "Session, 24 additions, 3 deletions removed" |

---

## Accessibility

### Label & Traits

| Element | Label | Traits |
|---------|-------|--------|
| **Badge container** | "24 additions, 3 deletions" | `.staticText` |
| **Addition count** | "24 additions" | Included in container |
| **Deletion count** | "3 deletions" | Included in container |

### Implementation

```swift
.accessibilityElement(children: .ignore)
.accessibilityLabel("\(stat.additions) addition\(stat.additions == 1 ? "" : "s"), \(stat.deletions) deletion\(stat.deletions == 1 ? "" : "s")")
```

### Screen Reader

**Badge in session row:**
```
"Session, API Auth, 2 minutes ago, ready for review, 24 additions, 3 deletions"
```

**Badge in card:**
```
"24 additions, 3 deletions
 Ready for review
 $ claude …"
```

---

## Mac vs Linux Rendering

### macOS

- Font rendering: Native system monospace (Menlo)
- Capsule shape: CACornerCurve.continuous (macOS 10.15+)
- Color accuracy: Exact RGB values per display profile
- Pasteboard: N/A (badge doesn't interact with clipboard)

### Linux

- Font stack: Monospace fallback (DejaVu Mono, Liberation Mono)
- Capsule: Cairo-rendered SVG with 6pt radius (may render less smooth)
- Color: GTK theme adjusts; use sRGB approximation
- Font size: May render 0.5–1pt smaller; consider platform adjustment

**Example Linux font stack:**
```css
font-family: "DejaVu Sans Mono", "Liberation Mono", "Ubuntu Mono", monospace;
```

---

## Mockup ASCII

### In Session Row (Plain Style)

```
╔════════════════════════════════════════════════════════════════╗
║ 🟢 API Auth        +127 −4      ready for review  5 min ago   ║
║   feature/oauth                                                ║
╚════════════════════════════════════════════════════════════════╝
```

### In Session Card (Chips Style)

```
┌──────────────────────────────────┐
│ 🟢 Ready for review    5 min ago │
│ API Auth                         │
│                                  │
│ ┌─────────────┐  ┌─────────────┐│
│ │ ✓ +127      │  │ ✗ −4        ││
│ └─────────────┘  └─────────────┘│
│                                  │
│ $ claude ask …                   │
└──────────────────────────────────┘
```

### Animation: Diff Update

```
Frame 1: Old stats displayed
┌───────────┬───────────┐
│ ✓ +127    │ ✗ −4      │
└───────────┴───────────┘
   (8s polling interval)
      ↓
Frame 2: Fetching new stats
┌───────────┬───────────┐
│ ✓ +127    │ ✗ −4      │  ← Fade out (75ms)
└───────────┴───────────┘

Frame 3: New stats arrive
┌───────────┬───────────┐
│ ✓ +131    │ ✗ −4      │  ← Fade in (75ms) with new numbers
└───────────┴───────────┘
```

---

## State Matrix

**All diff-stat badge states:**

| Additions | Deletions | Rendering | Style | Example |
|-----------|-----------|-----------|-------|---------|
| 0 | 0 | Nothing | — | (empty) |
| 1+ | 0 | `+N` only | Chips / Plain | `+42` |
| 0 | 1+ | `−M` only | Chips / Plain | `−3` |
| 1+ | 1+ | `+N −M` | Chips / Plain | `+127 −4` |
| Error | Error | Nothing | — | (empty) |
| Loading | — | Skeleton | — | ░░░░░░░ |

---

## Polling Performance

### Optimization: Ref-Counting

**Problem:** If 10 session cards are visible for the same session, naively polling 10 times wastes resources.

**Solution:** `DiffStatStore` ref-counts badges per session.
- 10 cards for session A: **1 polling task** (shared)
- Scroll out 5 cards: Task continues (count = 5)
- Last card disappears: Task cancels (count = 0)
- New card appears: Task restarts (count = 1)

**Cost per session:** Negligible git diff overhead (< 50 ms per 8 s)

### Logging & Diagnostics

**PerfLog entries (DiffStatStore line 75–76):**
```
DiffStatStore: refresh() took 23ms for session abc-123
DiffStatStore: refresh() failed for session xyz-789 (ENOENT)
```

**Used for:** Detecting slow repositories or network issues

---

## Usage Examples

### In a Session Row

```swift
VStack(alignment: .leading, spacing: 4) {
    HStack {
        StatusBadge(.working)
        Text("API Auth")
            .font(.headline)
        Spacer()
        SessionDiffStatView(session: session, diffStatStore: store.diffStatStore, style: .plain)
    }
    Text("branch: feature/oauth")
        .font(.caption)
}
```

### In a Session Card

```swift
VStack(alignment: .leading, spacing: 12) {
    HStack {
        StatusBadge(.readyForReview, variant: .prominent)
        Spacer()
        Text("5 min ago")
            .font(.caption)
    }
    Text(session.title)
        .font(.headline)
    
    HStack {
        SessionDiffStatView(session: session, diffStatStore: store.diffStatStore, style: .chips)
        Spacer()
    }
    
    Text("$ \(session.preview.command)")
        .font(.system(size: 11, design: .monospaced))
        .foregroundStyle(.secondary)
}
```

### Without Store (Fallback)

```swift
// If DiffStatStore is nil or not available:
SessionDiffStatView(session: session, diffStatStore: nil)
// Renders: (nothing — empty)
```

---

## Token References

| Token | Value | Used For |
|-------|-------|----------|
| `statusWorking` / `diffAdded` | Green (0.2, 0.75, 0.35) | Addition count color |
| `statusCrashed` / `diffRemoved` | Red (1.0, 0.3, 0.3) | Deletion count color |
| `diffAddedSurface` | Green @ 16% (dark) / 10% (light) | Addition bg |
| `diffRemovedSurface` | Red @ 16% (dark) / 10% (light) | Deletion bg |
| `FlotillaSpacing.xSmall` | 4 pt | Spacing between columns |
| `FlotillaRadius.control` | 6 pt | Capsule radius |
| `FlotillaStateOpacity.hover` | 8% | Hover background |

---

## Checklist for Implementation

- [x] Ref-counting poll task per session (not per badge)
- [x] 8-second polling interval (configurable for testing)
- [x] UI_TESTING=1 disables sleep in polling loop
- [x] Stale detection (60s without update)
- [x] Empty tree renders nothing (zero layout space)
- [x] Addition-only or deletion-only rendering (omit zeros)
- [x] Em-dash (−) not hyphen in deletion count
- [x] Comma separators for 1000+ line counts
- [x] Chips style: 16% bg opacity (dark), 10% (light)
- [x] Plain style: text-only, no background
- [x] Accessibility label includes "additions" / "deletions" plural
- [x] Lifecycle hooks on container view, not conditional-render subtree
- [x] Error handling silent (no banner; logged only)
- [x] Color contrast passes WCAG AA on both backgrounds

