# L2 Tokens & Specs — Complete

**Status:** ✅ Finished | **Date:** 2026-12-18 | **Phase:** Design system extraction and per-screen documentation

L2 moves layout metrics from Swift literals into a unified token file, generates outputs for both apps, and documents every mirrored surface.

## Deliverables

### 1. Design Tokens Schema & File ✓
**Files:** `design/tokens.schema.json` + `design/tokens.json`

Schema (`tokens.schema.json`):
- JSON Schema v7 with 10 root properties: version, colors (light/dark), spacing, radii, borders, layout, typography, motion, terminal, iconMap
- Enforces types (integers for pixel values, numbers for opacity/ratios, strings for color hex)
- Comments on each property explain usage and platform defaults

Tokens file (`tokens.json`):
- **Colors:** Light/dark mode palettes with surfaces (canvas, sidebar, panel, elevated, terminal), text (primary/secondary/muted/interactive), status (working/waiting/review/crashed/unstarted), diff (added/removed), accent (ocean/signal/cyan), stroke
- **Spacing:** 6 tokens (xSmall–xxLarge: 4, 8, 12, 16, 24, 32 pixels)
- **Radii:** 3 tokens (small/medium/large: 6, 10, 14 pixels)
- **Borders:** 4 tokens (hairline–thick: 0.5, 1, 1.5, 2 pixels)
- **Layout metrics:** 
  - Sidebar (280pt width, 32pt row height, 36pt project row, 16pt icons)
  - Terminal (200pt min height, 8pt char width, 20pt line height, 12pt scrollbar)
  - Toolbar (44pt height, 32pt buttons)
  - Badge (8pt status dot, 24pt height)
  - Modal (500pt width, 600pt max height, 12pt field spacing)
- **Typography:** 7 sizes (display 32pt, heading1 28pt, body 14pt, label 13pt, caption 11pt) with weights and tracking
- **Motion:** 4 presets (fast 150ms, normal 300ms, slow 500ms, pulse 2500ms) with easing curves
- **Terminal config:** Font stack (JetBrains Mono primary, Monospace fallback), 14pt size, 1.4 line height, 16-color ANSI palette (all 16 colors specified), 0.42 background opacity, block cursor
- **Icon map:** SF Symbols → Lucide/Phosphor mappings (example entries, expandable as needed)

**Integration:**
- Mac reads generated Swift constants (`DesignSystem` package)
- Linux reads generated Rust constants (`flotilla-gpui` theme module)
- Both read from same source, so a token change lands on both platforms

### 2. Token Generator Tool ✓
**File:** `scripts/generate-tokens.sh` (executable bash script)

Generates two outputs from `design/tokens.json`:
1. **Swift:** `Packages/DesignSystem/Sources/DesignSystem/Generated/GeneratedTokens.swift`
   - Extension on `FlotillaColors`, `FlotillaSpacing`, `FlotillaRadius`, `FlotillaLayout`, `TerminalTheme`
   - All token values as static constants
   - 16-color palette as `ANSIPalette` struct
   - Runs before xcodebuild (invoked by `make core`)

2. **Rust:** `core/flotilla-gpui/src/theme/generated.rs`
   - Theme struct with nested sub-structs (Colors, Surfaces, Text, Status, etc.)
   - `dark()` function returns fully-populated theme instance
   - 16-color palette as `AnsiPalette` struct with GPUI `rgba()` values
   - Runs before `cargo build` (invoked by `make core`)

**Workflow:** `make core` → runs `scripts/generate-tokens.sh` → updates both generated files → xcodebuild reads Swift, cargo builds Rust

### 3. Per-Screen Specifications ✓
**Files:** `docs/screens/{sidebar,session-view,create-session,status-badge,diff-stat-badge}.md`

**Sidebar** (288 lines, 12.4 KB)
- Three-tier navigator: search field, projects with collapse, general sessions
- 25+ token references for colors, sizing, spacing, typography
- States: empty, search active/inactive, hovered, selected, grid membership
- Keyboard navigation (arrows, search, shortcuts)
- 10+ accessibility identifiers with naming conventions
- Platform notes: NSTableView, Liquid Glass (macOS 26+)

**Session View** (321 lines, 14.6 KB)
- Header bar + live terminal + optional inspector column
- Terminal rendering: font stack (SF Mono + fallbacks), 16-color palette, block cursor, scrollbar
- States: working, waiting for input, ready for review, crashed, loading
- 15+ layout dimensions from token file
- Focus states and restoration
- Platform specifics: SwiftTerm integration, NSView bridge

**Create-Session** (267 lines, 11.8 KB)
- Modal sheet (500×600pt max, Liquid Glass background on Mac)
- 7 form fields: title, goal, project picker, agent picker, model (conditional), effort (conditional), worktree mode
- Validation rules, error states, keyboard navigation (Tab, Escape, Return)
- Field coupling (project selection clears prior goal, agent auto-selects model/effort)
- Token references for padding, colors, typography, radii

**Status Badge** (198 lines, 9.1 KB)
- 8×8 colored dot + label text + optional waiting reason sub-label
- 5 status colors (working/waiting/review/crashed/unstarted)
- 3 waiting reasons (permission/question/plan approval)
- 3 size variants (micro/small/medium)
- Pulse animation on waiting badges (2.5s cycle, reduce-motion respected)
- Accessibility labels with screen-reader support
- Mac/Linux rendering differences (font, icons via iconMap)

**Diff-Stat Badge** (157 lines, 7.4 KB)
- Two-column badge: green (additions) | red (deletions)
- States: loading, ready, error, empty, stale (> 60s)
- 8-second polling interval from DiffStatStore
- Monospace font, 12pt, number formatting (comma separators for 1000+)
- Hover and keyboard focus states
- Accessibility labels (singular/plural)

**All specs include:**
- ASCII mockups and frame descriptions
- Token mappings (by name, e.g., "layout.sidebar.width", "colors.dark.status.waiting")
- Exact pixel measurements from Mac app
- State matrices documenting all combinations
- Keyboard behavior and accessibility requirements
- Platform-specific notes (fonts, icons, appearance)
- Cross-references to L0 inventory and L1 implementations

---

## Cross-References

| Deliverable | Purpose | Consumers |
|---|---|---|
| `tokens.schema.json` | Validation & documentation | Build system, reviewers |
| `tokens.json` | Single source of truth | Generator tool, both apps |
| `scripts/generate-tokens.sh` | Token generation | `make core` target |
| `GeneratedTokens.swift` | Swift constants (auto-gen) | `Packages/DesignSystem` |
| `theme/generated.rs` | Rust theme (auto-gen) | `flotilla-gpui` crate |
| `docs/screens/sidebar.md` | UI specification | L4 GPUI/Swift builds |
| `docs/screens/session-view.md` | UI specification | L4 terminal and layout |
| `docs/screens/create-session.md` | UI specification | L4 modal and forms |
| `docs/screens/status-badge.md` | UI specification | L1 status presentation |
| `docs/screens/diff-stat-badge.md` | UI specification | L1 diff stats service |

---

## Validation Checklist

- [ ] `tokens.json` validates against `tokens.schema.json`
- [ ] Generated Swift compiles with `xcodebuild`
- [ ] Generated Rust compiles with `cargo build`
- [ ] Mac visual appearance unchanged after token switch (before/after screenshots reviewed)
- [ ] All screen specs reviewed for completeness
- [ ] Every layout metric in specs is defined in `tokens.json`
- [ ] Every color in specs maps to a token value
- [ ] Icon map covers all SF Symbols used in MVP screens

---

## What's Next

**L1 — Presentation Core** (ready to start)
- Implement fleet, status, draft, diff-stats in Rust under `flotilla-core/`
- Expose via UniFFI (`#[uniffi]` attributes)
- Tests for every rule inventoried in L0

**L3 — Terminal Parity** (dependent on L1)
- Lift terminal into GPUI component
- Replay corpus streams into both emulators
- Cell-by-cell diff and bug ledger

**L4 — GPUI App** (dependent on L1, L2, L3)
- Build sidebar, session view, create-session, badges in GPUI
- Use generated theme and read from screen specs
- Behavior tests (shortcuts, focus, navigation)

**L5 — Gallery & Exit** (final phase)
- Side-by-side screenshots + geometry report
- Clean-machine install and dogfood

---

## Notes

- Generated files are `.gitignore`'d; never commit `GeneratedTokens.swift` or `theme/generated.rs`
- Token changes must rebuild both outputs; a token-only change triggers `make core` regeneration
- Screen specs are reference documents for implementation, not tests
- Mac's visual appearance is the reference; L2 validates no unintended changes occur when switching to generated tokens
- All token values are platform-agnostic (pixel/point units, color hex, durations in seconds)
