# Flotilla Session View Specification

**Sources:** 
- `Flotilla/Features/Session/TerminalHostView.swift` (AppKit bridge, NSViewRepresentable)
- `Flotilla/Features/Session/SessionCard.swift` (card variants: row, tile, board, compact)
- `Flotilla/Features/Session/SessionBar.swift` (session header + controls)

## Overview

The session view is a full-screen or modal workspace that displays an active agent session. It combines a terminal emulator (SwiftTerm via NSViewRepresentable), session metadata (title, status, model/effort), and action controls. The terminal is the primary surface; metadata and controls frame it.

## Element Tree (Full Session Presentation)

```
Session Container (NavigationSplitView detail column)
├── Session Header Bar (top, 44pt height target)
│   ├── Status badge (compact, 8×8 circle or 16×16 badge)
│   ├── Session title (13–17pt semibold, truncate)
│   ├── Agent + model info (11–12pt, secondary)
│   ├── Effort indicator (optional tint, caption)
│   ├── Spacer
│   └── Action buttons (icons, 22×22 or 28×28 hit target)
│       ├── Focus / fullscreen
│       ├── Split / layout toggle
│       ├── Settings / overflow menu
│       └── Close (X, if modal)
├── Terminal Area (full remaining height/width)
│   ├── Glass backdrop (HUD material, behind window blend)
│   ├── XirpTerminalContainerView (AppKit NSView host)
│   │   ├── Terminal insets (8pt all sides, configurable)
│   │   ├── SwiftTerm renderer (NSView)
│   │   │   ├── Grid cells (monospaced, 12–14pt typical)
│   │   │   ├── Cursor block (inverted text color, blinking or solid)
│   │   │   ├── Selection highlight (blue-ish overlay)
│   │   │   └── Scrollbar (AppKit-native or custom)
│   │   └── Focus indicator (optional ring, Liquid Glass mode)
│   └── Bottom action bar (optional, layout-dependent)
│       ├── Input prompt (e.g., "⏳ Waiting for input")
│       ├── Action buttons (Send, Cancel, etc.)
│       └── Input field (if applicable)
└── Inspector Column (docked right, conditional)
    ├── Git sidebar (branch, diff stat, file tree)
    ├── Screenshot panel (image display, zoom)
    └── Diff detail (commit, hunk view)
```

## Token References

### Sizing & Layout

| Element | Token | Value |
|---------|-------|-------|
| **Session header height target** | — | 44pt |
| **Status badge (compact)** | — | 8×8 pt circle |
| **Status badge (expanded)** | — | 16×16 pt with label |
| **Terminal insets (all sides)** | system | 8pt (top, left, bottom, right) |
| **Terminal font size** | system | 12–14pt monospaced (SwiftTerm default) |
| **Terminal line height** | — | 1.2–1.5× font size (SwiftTerm computed) |
| **Scrollbar width** | system | 12pt (AppKit standard) |
| **Action button hit target** | `FlotillaControlHeight.large` | 44pt |
| **Action button icon** | system | 16–22pt SF Symbol |
| **Status label font** | system | 10pt medium (caption2) |
| **Session title font** | system | 13–17pt semibold |
| **Model/agent subtitle font** | system | 11–12pt regular (caption2) |
| **Inspector min width** | `FlotillaLayoutWidth.inspectorMin` | 280pt |
| **Inspector ideal width** | `FlotillaLayoutWidth.inspectorIdeal` | 360pt |
| **Inspector max width** | `FlotillaLayoutWidth.inspectorMax` | 480pt |

### Colors & Styling

#### Background
- **Terminal canvas:** `FlotillaColors.terminalCanvas` (10/10/12 dark, 28/28/30 light)
- **Glass backdrop:** `.hudWindow` NSVisualEffectView material, behind-window blend
- **Glass tint opacity:** `FlotillaGlassTint.terminal` (0.48)
- **Fallback (glass-off):** Opaque `terminalCanvas`

#### Text & Content
- **Foreground:** Default terminal ANSI 16-color palette (from SwiftTerm)
- **Muted text:** `textSecondary` (white @ 0.72 dark, black @ 0.68 light)
- **Selection highlight:** Blue-ish overlay (SwiftTerm configurable, typically `#0A84FF` or system blue)
- **Cursor:** Inverted text (SwiftTerm default block cursor)

#### Status Badges (from `StatusPresentation`)
| Status | Color | Label |
|--------|-------|-------|
| Working | `statusWorking` (teal) | "Working" |
| Waiting for Input | `statusWaitingForInput` (orange) | "Needs Answer" / "Needs Permission" / "Plan Ready" |
| Ready for Review | `statusReady` (cyan) | "Ready for Review" |
| Crashed | `statusCrashed` (red) | "Crashed" |
| Idle | `statusIdle` (muted) | "Unstarted" |

### Header Bar Styling
- **Background:** `surface` (22/22/26 dark, 255/255/255 light)
- **Border bottom:** `separator.opacity(0.75)` hairline (0.5pt)
- **Title text:** `textPrimary`
- **Subtitle text:** `textSecondary`
- **Effort tint:** `effort.tint` (cool-to-hot ramp per AgentEffort)
- **Padding:** 12pt horizontal, 8pt vertical

## Terminal Rendering

### Font Stack
- **Primary:** SF Mono (macOS system monospace)
- **Fallback:** Monaco (if unavailable)
- **Fallback 2:** Courier New (last resort)
- **Ligatures:** Disabled (agent terminal output requires character-by-character fidelity)

### ANSI 16-Color Palette Reference

SwiftTerm implements standard ANSI colors (from `terminalkit-xirp` compatibility):

```
Color 0–7: Normal intensity
  0 = Black       4 = Blue        8 = Bright black (gray)
  1 = Red         5 = Magenta     9 = Bright red
  2 = Green       6 = Cyan       10 = Bright green
  3 = Yellow      7 = White      11 = Bright yellow

Color 8–15: Bright intensity
 12 = Bright blue
 13 = Bright magenta
 14 = Bright cyan
 15 = Bright white
```

**Mapping:** Terminal emulator receives raw ANSI sequences (e.g., `\x1b[32m` for green text, `\x1b[41m` for red background).

### Cursor Styling
- **Style:** Block (solid rectangle, fills one cell)
- **State when focused:** Visible, blinking or solid per platform preference
- **State when blurred:** Hidden or translucent (SwiftTerm configurable)
- **Color:** Inverted (white text on black background → black text on white cell)
- **Animation:** Blink rate from system (typically 500ms on/off)

### Selection & Copy
- **Selection color:** Blue overlay, ~40% opacity
- **Selection text:** Readable over overlay (white on darker blue)
- **Copy action:** ⌘C or right-click context menu
- **Paste action:** ⌘V or middle-click (if enabled)
- **Clear selection:** Click elsewhere or press Escape

### Scrollbar
- **Appearance:** AppKit native scroll indicator
- **Width:** 12pt (shows only on hover or when scrolling in some modes)
- **Position:** Right edge of terminal
- **Scroll wheel:** Supported (macOS trackpad or mouse wheel)
- **Keyboard:** Page Up/Down, arrow keys (when terminal has focus)

## Terminal Interaction & Focus

### Focus States

#### Focused Terminal
- **Cursor visible:** Block cursor rendered, blinking
- **Input active:** Keystrokes sent to PTY immediately
- **Keyboard shortcuts:** Minimal interception (Shift+Return → multiline newline only)
- **Mouse:** Clicks and selection work in terminal
- **Scroll:** Mouse wheel scrolls scrollback
- **Visual:** No border or ring; reliance on cursor visibility

#### Blurred Terminal
- **Cursor hidden or dimmed:** Depends on configuration
- **Input inactive:** Keystrokes go to app-level handlers (undo, find, etc.)
- **Mouse:** Click to refocus; right-click on selection shows copy menu
- **Scrollback accessible:** Read-only scroll through past output

### Focus Request & Restoration
- **On session open:** Terminal receives focus automatically (`.isFocused = true`)
- **On re-mount:** Focus state preserved from previous presentation
- **Window activation:** Focus returned to terminal if it was focused before window lost activation
- **Platform bridge:** `DispatchQueue.main.async { window.makeFirstResponder(terminalView) }`

### Resize Behavior
- **Container resize:** Terminal immediately reflows to new dimensions
- **PTY sync:** `syncTerminalSizeIfReady()` pushes new column/row count to PTY via SIGWINCH
- **Scrollback preservation:** Terminal history scrolled but preserved (SwiftTerm maintains buffer)
- **Cursor position:** Recalculated after reflow
- **No data loss:** Output during resize is buffered and displayed after reflow

### Keyboard Shortcuts (Terminal-Specific)
- **Shift+Return:** Send multiline newline (Shift+Return handler in `XirpTerminalContainerView`)
- **⌘C:** Copy selection (or send SIGINT if no selection)
- **⌘V:** Paste from clipboard
- **Scroll shortcuts:** Page Up, Page Down, Cmd+Home, Cmd+End (when focused)

## Session States & Visual Feedback

### Working
- **Status badge:** Teal circle, animated pulse (optional, respects reduce-motion)
- **Terminal:** Live, cursor blinking, output flowing
- **Bottom bar:** Empty or hidden
- **User can:** Read output, focus terminal, scroll, copy

### Waiting for Input
- **Status badge:** Orange circle
- **Status label:** "Needs Answer" (question), "Needs Permission" (lock), or "Plan Ready" (checklist)
- **Terminal:** Frozen at last output (no new data)
- **Bottom bar:** Visible with action buttons and optional prompt
  - Example: "👤 Approve plan?" + [Yes] [No] buttons
  - Or: "🔑 Grant permission?" + [Grant] [Deny] buttons
- **Visual cue:** Highlight focus-bar action cluster (orange or accent tint)

### Ready for Review
- **Status badge:** Cyan circle
- **Status label:** "Ready for Review"
- **Terminal:** Frozen, full history visible
- **Bottom bar:** May show commit summary or action buttons
- **User can:** Scroll full history, review output, approve for publication

### Crashed
- **Status badge:** Red circle
- **Status label:** "Crashed"
- **Terminal:** Shows last output + crash/error message (exit code, signal)
- **Bottom bar:** Restart button (or "Restart Session" in context menu)
- **Visual emphasis:** Optional error tint on header

### Loading (Initial Launch)
- **Status badge:** Spinning dots or progress indicator
- **Terminal area:** May show "Launching…" message or loading spinner
- **User can:** Cancel (close session)

### Empty / No Content
- **Status badge:** Idle (muted)
- **Terminal:** Blank or placeholder message
- **User can:** Send input or close

## SessionCard Variants

The same `Session` model renders in four UI variants, each with different layouts. Only the full **session view** is covered here; others are reference contexts.

### Full Session Presentation (Implied in Detail Column)
- Not an explicit `.board` or `.tile` variant, but the terminal + header bar combination
- Analogous to SessionCard `.board` variant when expanded, but with live terminal instead of static preview

## Bottom Action Bar

When present, appears above or below the terminal:

```
Bottom Bar (HStack or VStack, depending on layout)
├── Prompt label (e.g., "⏳ Waiting for input", optional icon + text)
├── Spacer
├── Action button 1 (e.g., "Send" / "Yes")
├── Action button 2 (e.g., "Cancel" / "No")
└── Input field (optional text entry for user response)
```

### Token References (Bottom Bar)
- **Background:** `surface`
- **Border top:** `separator` hairline
- **Padding:** 12pt horizontal, 8pt vertical
- **Button height:** 28pt (small hit target)
- **Button corner radius:** `FlotillaRadius.control` (6pt)
- **Text:** 11–12pt caption
- **Input field:** 28pt height, monospaced font (12pt)

## Accessibility

### Identifiers
- **Terminal container:** `"TerminalView.<SessionTitle>"` (optional, for testing)
- **Status indicator:** `"SessionBar.Status"` or inline with session title
- **Action buttons:** Named per action (e.g., `"SessionBar.FocusButton"`, `"SessionBar.SettingsMenu"`)
- **Bottom input:** `"BottomBar.PermissionInput"` (if applicable)

### Labels & Descriptions
- **Terminal area:** `"Terminal session, <title>, status: <status>"` (accessibility description)
- **Status badge:** Read as `StatusPresentation.label(for: session.status, waitingReason:)`
  - Example: "Ready for Review" (not just the color)
- **Focus button:** "Focus on this session" or "Maximize"
- **Effort indicator:** Read as `"Effort level: <name>"` (e.g., "high")

### Keyboard Navigation
- **Tab through header controls:** Status → Title → Effort indicator → Action buttons
- **Escape to exit focus mode:** From terminal back to sidebar (platform convention)
- **Return in input field:** Submit response (bottom bar)
- **Shift+Return in terminal:** Multiline newline (not Tab, to preserve accessibility)

## Platform Specifics

### macOS
- **Terminal rendering:** SwiftTerm (NSView, full color support, GPU-accelerated)
- **Glass effects:** Optional Liquid Glass overlay (macOS 26+ only)
- **Focus:** AppKit first-responder model; terminal is `NSView` subclass
- **Clipboard:** `NSPasteboard` for copy/paste
- **Font stack:** SF Mono available on all recent macOS

### Cross-Platform Considerations
- **Font fallback:** Always have Monaco or Courier New as fallback for custom environments
- **Terminal emulator:** SwiftTerm abstraction means changes to escape sequence handling are confined to that package
- **Scrollbar:** Native to each platform (AppKit on macOS, UIKit scroll view on iOS)

## L0 Inventory References

- **Terminal sizing & focus:** `TerminalHostView`, `XirpTerminalContainerView` (TerminalHostView.swift, lines 1–283)
- **Terminal PTY sync:** `syncTerminalSizeIfReady()` (line 162–167)
- **Terminal focus request:** `requestTerminalFocusIfNeeded()` (line 214–224)
- **Glass backdrop:** `.hudWindow` NSVisualEffectView (line 68–102)
- **Status presentation:** `StatusPresentation` (DesignSystem package, colors + labels per status/reason)
- **Session model:** `Session` struct (SessionKit, includes title, goal, agent, model, effort, status, worktree)
- **SessionCard component:** Reusable card UI for tile/board/row/compact presentations (SessionCard.swift)

## Notes for L1 (Rust/GPUI Implementation)

### Equivalent GPUI Components Needed
- **Window/Panel:** Hosting terminal surface
- **Flex container:** Layout header, terminal, bottom bar
- **Text rendering:** Monospaced font with ANSI color support
- **Input bridging:** Capture PTY size, focus state, keyboard events (via NSView host or native GPUI terminal widget)
- **Scrollback:** Ring buffer management (256 KB, persisted per session)
- **Selection & copy:** Coordinate with platform clipboard

### Measurement Points
- Sidebar width measured from Layout width tokens (see `FlotillaLayoutWidth`)
- Terminal grid dimensions computed from container bounds + insets + font metrics
- Header bar height adaptive based on content (status badge + title + buttons)

### Open Questions for L1
- Will GPUI provide native terminal emulation, or continue using NSView bridge?
- How are ANSI escape sequences handled?
- What is the scrollback ring buffer integration strategy (persistent store)?
- How are PTY size changes (SIGWINCH) communicated back to the process?
