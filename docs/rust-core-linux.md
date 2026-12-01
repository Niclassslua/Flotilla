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
| Look | Recognizably the same app: same tokens, layout, hierarchy and wording | Shared token file plus a side-by-side gallery reviewed by a person (L2, L5) |
| Platform material | Deliberate stand-ins, decided once | Decision list below |

Pixel identity is not a goal. SwiftUI draws Liquid Glass, SF Pro and native
controls; GPUI draws its own and has none of them. Screenshots are compared
by eye, never asserted in tests, per the project's UI test rule
(`CLAUDE.md`): a styling assertion breaks on every intended change and
catches nothing a glance would miss.

## Ground rules

Same as the M2 slices, plus two:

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
7. **Behavior by test, look by eye.** GPUI tests (`VisualTestContext`:
   `simulate_keystrokes`, `debug_bounds`) cover shortcuts, focus and
   multi-step flows only.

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

Decided once here so no screen improvises:

- **Glass** → flat tinted surface: `surface` / `surfaceElevated` tokens
  plus the elevation token's shadow. No blur.
- **SF Pro** → Inter for UI text, with the type scale from the token file;
  the terminal keeps its Nerd Font stack (JetBrains Mono first), which is
  available on Linux.
- **SF Symbols** → a permissive icon set (Lucide, ISC) mapped by name from
  the glyph names `present/status.rs` returns. The map is a table in the
  token file; an unmapped name fails the build, not the screen.
- **Provider logos** → the same image files exported from
  `ProviderLogos.xcassets`.
- **Menus, sheets, popovers** → GPUI's own, matching layout and wording.
- **Accessibility** → none on Linux (accepted in M0).

### Tokens: one file, two generated outputs

`design/tokens.json` holds light and dark colors, the type scale, spacing,
corner radii, elevation, motion durations, the terminal font stack and
palette, and the icon map. A small generator (Rust, run by `make core`)
writes `DesignSystem`'s Swift constants and `flotilla-gpui`'s theme. Neither
generated file is edited by hand, so a token change cannot land on one side
only. The Mac's look must not change when it switches to generated tokens:
L2 checks that with before/after screenshots.

### Fixtures: one fleet, both apps

`BoardDemoFixtures` becomes JSON that the core loads into an in-memory store
(`FLOTILLA_DEMO_DATA=1` on the Mac keeps working, now reading the JSON).
Each fixture names a state: empty fleet, mixed statuses, every waiting
reason, crashed, long titles, many projects, an unreadable row. Both the
gallery and the GPUI tests use these.

## Phases

Each phase ends green across: Rust tests on macOS and the Linux VM, the
package tests, and `make test`. It is committed and pushed to the branch.

**L0: Characterize.**
- Inventory every rule the MVP views read, with file and line, and mark
  which phase moves it. The table above is the starting point.
- Pin current Swift behavior: fleet tree and search, attention groups,
  status presentation for every status × reason, draft rules, diff-stat
  polling cadence.
- Convert `BoardDemoFixtures` to JSON fixtures; the Mac demo reads them.
- Record a terminal corpus: real Claude, Codex and OpenCode sessions
  (startup, a turn, a permission dialog, a diff preview, resize), vim,
  `htop`, and `vttest` screens, as raw byte streams with their sizes.

**L1: Presentation core.**
- `present/` in flotilla-core: fleet, status, draft, diff stats, exposed
  through UniFFI and through `Core` snapshots.
- The Mac switches to them behind its existing types; the Swift copies are
  deleted. Parity tests run the L0 pins through Rust.

**L2: Tokens.**
- `design/tokens.json`, the generator, and generated outputs for both apps.
- Mac before/after screenshots of every fixture state, reviewed by a person:
  no visible change.

**L3: Terminal parity.**
- Lift the M0 spike's terminal into a `flotilla-gpui` component that attaches
  to the core's tmux sessions.
- Grid harness: replay each corpus stream at its recorded size into SwiftTerm
  (a Swift test) and `alacritty_terminal` (a Rust test), dump each final grid
  as text plus per-cell foreground, background and attributes, and diff them.
- Each difference is fixed or recorded with its cause in the ledger. The
  harness runs in CI so a dependency bump that changes rendering shows up.

**L4: The app.**
- Sidebar, session view with terminal, create-session sheet, status badges
  and diff stats, all reading `Core` snapshots and events. Layout follows
  the Mac's structure and spacing tokens.
- GPUI behavior tests: create-session shortcut and focus, sidebar keyboard
  navigation, selection surviving a status change, terminal focus and resize.

**L5: Gallery and exit.**
- Gallery: launch each app on each fixture state, capture the window (the
  Mac via `screencapture -l`, Linux from the VM's X11 display), and publish
  one page with each pair side by side. Rerun after every UI change; a person
  signs off on each pair, and differences are fixed or listed as intended.
- Supported matrix: distributions, architectures, tmux and git minimums,
  install format. Provider paths and versions recorded in `docs/providers/`.
- Exit, as in rust-core.md: a clean-machine install and dogfood covers create,
  terminal input/output and resize, status, diff, restart/reattach, delete
  and error recovery, without touching the Mac's data. Includes Claude's
  Linux trust prompt, which preselects "No, exit"
  (`docs/providers/CHANGES.md`): the app shows it and never answers it.

## Bug ledger

| ID | Bug | Status | Where | Fix and test |
|---|---|---|---|---|
| | *(filled per phase)* | | | |

## Final report per phase

Moved items with Swift and Rust line counts, tests added, gallery pairs
reviewed (L2, L5), terminal differences (L3), and every bug found with its
status.

## Open questions

- **Look:** this plan aims for "recognizably the same app". If the target is
  closer to screen-by-screen identity, L4 needs a per-screen spec and more
  gallery states.
- **Icon set:** Lucide is the default. Phosphor (MIT) has more glyph
  variants if the map runs short.
- **Install format:** AppImage, deb or Flatpak. Decided in L5 from the
  supported matrix.
