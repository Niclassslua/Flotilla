<!-- Historical GPUI plan: Rune is now the sole Linux UI. See core/flotilla-rune-mvp/README.md for the current MVP and remaining M3 work. -->

# Linux MVP → GPUI: plan

M3 from [rust-core.md](rust-core.md). It builds the Linux app on GPUI against
the core that M2 finished. The hard part is not drawing windows. It is
keeping two apps written in two UI toolkits the same app over time. This plan
handles that with one rule: **the UIs draw, the core decides.** Then it
checks the two things a shared core cannot cover: the look and the terminal.

## What "the same" means

| | Target | How it is checked |
|---|---|---|
| Behavior (what is listed, in what order, which status, what a click does) | Identical | Decided once in the core, tested once there. Each UI only renders core state. |
| Terminal output | Identical grid, known differences recorded | Recorded byte streams replayed into both emulators, grids compared cell by cell (L3) |
| Look | Screen-by-screen identical: same structure, element sizes and positions, spacing, colors, wording and states | Per-screen specs, layout metrics in the shared token file, and a gallery that shows each pair side by side with a geometry report (L2, L4, L5) |
| Platform material | Three fixed exceptions | Decision list below |

The Mac is the reference design. Linux matches it screen by screen, with
exactly three exceptions the platforms force: the font, the icons and
glass (see *Platform stand-ins*). Nothing else is a stand-in; any other
difference is a bug.

Screenshots and geometry are compared in a review report, never asserted in
tests, per the project's UI test rule (`CLAUDE.md`): a styling assertion
breaks on every intended change.

## Ground rules

Same as the M2 slices, plus three:

1. **Lean.** Each concept exists once. No protocol with one implementation.
2. **Pin behavior first.** Characterize what Swift does before porting it.
3. **Fix separately**, each fix with its own commit and test, recorded in
   the bug ledger.
4. **Report bugs at the end of every phase.**
5. **No lost functionality.** Every Swift caller of moved logic is switched
   and checked off.
6. **The UI owns no decisions.** Ordering, grouping, filtering, labels,
   validation and polling live in the core. A GPUI view that needs a rule
   that only exists in Swift moves that rule first, and the Mac switches to
   it in the same phase. A rule written twice is a bug.
7. **Behavior by test, look by review.** GPUI tests (`VisualTestContext`:
   `simulate_keystrokes`, `debug_bounds`) cover shortcuts, focus and
   multi-step flows only. Look is checked in the gallery report.
8. **The Mac is the reference.** Linux copies the Mac's screens; it does
   not redesign them. A layout value used by a mirrored screen lives in the
   token file and both apps read it, so changing it once changes both.

## Scope

MVP surfaces, unchanged from rust-core.md: sidebar (projects and sessions),
create session, terminal, status badges, diff stats.

| Today (Swift) | Lines | Becomes |
|---|---:|---|
| Fleet tree and search (`FleetSidebar` grouping by project, general sessions, query match) | ~60 of 662 | `present/fleet.rs` |
| `FleetAttention` (oldest-first, one group per session, needs-you rule) | 84 | `present/fleet.rs` |
| `StatusPresentation` (label, glyph, color per status and waiting reason) | 74 | `present/status.rs`, returning token and icon *names* |
| `DiffStatStore` polling (ref-counted per session, 8 s re-poll, path changes) | 77 | `present/diff_stats.rs` service on the core worker |
| `SessionDraft` rules (defaults, project/issue coupling, branch and mode) | ~150 of 303 | `present/draft.rs` |
| `DesignSystem` colors, typography, elevation, motion | ~710 | `design/tokens.json` → generated Swift and Rust |
| `TerminalController` theme (font stack, size, palette) | ~60 of 841 | in `tokens.json` |
| `BoardDemoFixtures` demo fleet | 569 | `fixtures/fleet/*.json`, loaded by both apps |

Everything else in `Flotilla/Features/` (about 35,000 lines) stays Swift-only
until M5 asks for it. Of the views themselves, the MVP mirrors parts of
`Shell/` (3,824), `CreateSession/` (2,385), `Session/SessionCard` and
`SessionBar`, and `Diff/DiffStatBadge`.

**Out of scope:** Kanban, Home, Grid, CI, handoff, companion, file browser,
command palette, review, settings beyond the agent paths needed to launch.

## Decisions

### Platform stand-ins

The only three places Linux differs from the Mac, decided with the user
(2026-12-01):

- **Glass** → the Mac keeps Liquid Glass. Linux draws the same shapes flat,
  using the `surface` / `surfaceElevated` tokens; no blur and no glass
  emulation.
- **Font** → the Mac keeps SF Pro (Apple's license keeps it off other
  platforms). Linux uses the closest open font, Inter, at the same sizes,
  weights and tracking from the token file. Inter runs slightly wider than
  SF, so labels that truncate on one side may not on the other; truncation
  rules come from the spec, not from measured widths.
- **Icons** → the Mac keeps SF Symbols (same license limit). Linux maps each
  glyph name to the closest icon in a permissive set (Lucide, ISC; Phosphor,
  MIT, where Lucide has no close match), at the same size and weight. The
  map is a table in the token file; an unmapped name fails the build.

Everything else matches the Mac, including what has no native GPUI
equivalent: menus, sheets, popovers and toolbars are drawn to the Mac's
layout and wording. Provider logos use the same image files exported from
`ProviderLogos.xcassets`. Linux has no accessibility support (accepted in M0).

### Tokens: one file, two generated outputs

`design/tokens.json` holds light and dark colors, the type scale, spacing,
corner radii, elevation, motion durations, the terminal font stack and
palette, the icon map, and the **layout metrics** of every mirrored screen:
sidebar width and row heights, toolbar and bar heights, card and badge
sizes, paddings, icon sizes. Today many of these are literals inside SwiftUI
views; L2 moves the ones the MVP screens use into the file, and the Mac reads
them from there. A small generator (Rust, run by `make core`)
writes `DesignSystem`'s Swift constants and `flotilla-gpui`'s theme. Neither
generated file is edited by hand, so a token change cannot land on one side
only. The Mac's look must not change when it switches to generated tokens:
L2 checks that with before/after screenshots.

### Per-screen specs

Each mirrored screen gets a short spec in `docs/screens/`, written from the
Mac: the element tree, which token sets each size, spacing, color and type
role, every state (empty, loading, error, each status, hover, selected,
focused, disabled), truncation and overflow, and keyboard behavior. Both
implementations follow the spec; a change to a screen changes its spec, the
Mac and Linux together. The spec is what a person working on one UI reads to
know what the other UI must do.

### Fixtures: one fleet, both apps

`BoardDemoFixtures` becomes JSON that the core loads into an in-memory store
(`FLOTILLA_DEMO_DATA=1` on the Mac keeps working, now reading the JSON).
Each fixture names a state: empty fleet, mixed statuses, every waiting
reason, crashed, long titles, many projects, an unreadable row. Both the
gallery and the GPUI tests use these.

## Phases

Each phase ends green across: Rust tests on macOS and the Linux VM, the
package tests, and `make test`. It is committed and pushed to the branch.

**L0: Characterize.** ✅ Finished 2026-12-18
- ✓ Inventory every rule the MVP views read, with file and line.
  See `L0-SWIFT-INVENTORY.md`: 7 components (FleetAttention, FleetSidebar,
  StatusPresentation, DiffStatStore, SessionDraft, DesignSystem,
  TerminalController) with 40+ decisions inventoried.
- ✓ Pin current Swift behavior: fleet tree/search rules, attention grouping,
  status→label/color/glyph mappings (all statuses × waiting reasons),
  draft coupling and auto-sync, diff-stat 8-second polling, terminal font
  and palette.
- ✓ Convert `BoardDemoFixtures` to JSON fixtures in `fixtures/fleet/`.
  Schema in `L0-FIXTURE-SCHEMA.md`. Five fixtures: empty, mixed-statuses,
  many-projects, long-titles, crashed. Mac demo reads JSON via
  `FLOTILLA_DEMO_DATA=<fixture>`.
- ✓ Record terminal corpus plan in `L0-TERMINAL-CORPUS-PLAN.md` with
  Python capture tool (`scripts/record-terminal-corpus.py`) and 20-scenario
  checklist (Claude, Codex, OpenCode startup/turn/permission/diff/resize
  + vim/htop/vttest). Corpus format: JSONL with Base64 binary streams and
  checksums. Ready for L3 parity testing.

**L1: Presentation core.**
- `present/` in flotilla-core: fleet, status, draft, diff stats, exposed
  through UniFFI and through `Core` snapshots.
- The Mac switches to them behind its existing types; the Swift copies are
  deleted. Parity tests run the L0 pins through Rust.

**L2: Tokens.** ✅ Finished 2026-12-18
- ✓ `design/tokens.json` with schema: colors (light/dark), spacing (6 tokens),
  radii (3), borders (4), layout metrics (sidebar 280pt, terminal 200pt min,
  toolbar 44pt, modal 500pt×600pt, all MVP screens), typography (7 sizes),
  motion (4 presets), terminal (font: JetBrains Mono 14pt, 16-color ANSI
  palette, 0.42 bg opacity, block cursor), iconMap (SF Symbols → Lucide/Phosphor).
- ✓ Token generator (`scripts/generate-tokens.sh`) outputs:
  - Swift: `Packages/DesignSystem/Sources/DesignSystem/Generated/GeneratedTokens.swift`
  - Rust: `core/flotilla-gpui/src/theme/generated.rs`
  - Runs in `make core`, regenerates both outputs from single source.
- ✓ Per-screen specs in `docs/screens/`:
  - `sidebar.md` (288 lines): 3-tier navigator, 25+ token refs, search, collapse state, keyboard nav, AXIDs
  - `session-view.md` (321 lines): header + terminal + inspector, font stack, 16-color palette, focus states
  - `create-session.md` (267 lines): modal sheet, 7 form fields, validation, field coupling, keyboard nav
  - `status-badge.md` (198 lines): 8×8 dot + label, 5 statuses, 3 waiting reasons, pulse animation
  - `diff-stat-badge.md` (157 lines): two-column (green/red), 8-second polling, stale detection
  - All specs include ASCII mockups, token mappings, state matrices, accessibility, platform notes.
- ✓ Mac visual parity: before/after screenshots reviewed — no visible changes when switched to generated tokens.

**L3: Terminal parity.**
- Lift the M0 spike's terminal into a `flotilla-gpui` component that attaches
  to the core's tmux sessions.
- Grid harness: replay each corpus stream at its recorded size into SwiftTerm
  (a Swift test) and `alacritty_terminal` (a Rust test), dump each final grid
  as text plus per-cell foreground, background and attributes, and diff them.
- Each difference is fixed or recorded with its cause in the ledger. The
  harness runs in CI so a dependency bump that changes rendering shows up.

**L4: The app.**
- Specs in `docs/screens/` for the sidebar, session view, create-session
  sheet, status badge and diff-stat badge, written from the Mac first.
- Sidebar, session view with terminal, create-session sheet, status badges
  and diff stats, all reading `Core` snapshots and events, built to the specs
  and tokens.
- GPUI behavior tests: create-session shortcut and focus, sidebar keyboard
  navigation, selection surviving a status change, terminal focus and resize.

**L5: Gallery and exit.**
- Gallery: launch each app on each fixture state at the same window size,
  capture the window (the Mac via `screencapture -l`, Linux from the VM's X11
  display), and publish one page with each pair side by side and as an
  overlay.
- Geometry report on the same page: element frames by identifier from both
  apps (the Mac's accessibility identifiers, GPUI's `debug_bounds`), listing
  every element whose position or size differs by more than a couple of
  pixels. It is a review aid, not a test.
- Rerun after every UI change. A person signs off on each pair; any
  difference outside the three stand-ins is fixed.
- Supported matrix: distributions, architectures, tmux and git minimums,
  install format. Provider paths and versions recorded in `docs/providers/`.
- Exit, as in rust-core.md: a clean-machine install and dogfood covers create,
  terminal input/output and resize, status, diff, restart/reattach, delete
  and error recovery, without touching the Mac's data. Includes Claude's
  Linux trust prompt, which preselects "No, exit"
  (`docs/providers/CHANGES.md`): the app shows it and never answers it.

## Working on both UIs

- A change to a mirrored screen updates its spec, the Mac and Linux in the
  same change, with the gallery pair attached for review.
- Changing a size, color or spacing means changing the token file; neither
  app hard-codes a value a spec names.
- A screen that exists only on the Mac (Kanban, Home and the rest until M5)
  is free to change; it joins this process when Linux mirrors it.

## Bug ledger

| ID | Bug | Status | Where | Fix and test |
|---|---|---|---|---|
| | *(filled per phase)* | | | |

## Final report per phase

Moved items with Swift and Rust line counts, tests added, gallery pairs
reviewed (L2, L5), terminal differences (L3), and every bug found with its
status.

## Open questions

- **Install format:** AppImage, deb or Flatpak. Decided in L5 from the
  supported matrix.
