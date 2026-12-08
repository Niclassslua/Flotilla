# Rune Visual Parity — Round 2

## Context

[Round 1](rune-visual-parity.md) brought Rune into structural and functional parity across the shell, Home widgets, Focus, Grid, Board, Inspector, Review, Project Tools, Settings, and Session Handoff, and passed paired Dark and Light `baseline` geometry comparisons.

This Round 2 audit captures the remaining visual and polish differences observed when comparing paired screenshots from December 8, 2026 across both the automated `baseline` / `baseline-light` suites (`build/desktop-parity/`) and surface captures (`docs/plans/mac-reference/captures/` vs. `build/desktop-parity/extra/`): Home, Empty Home, Focus, Board, New Session Launcher, Command Palette, Handoff, Settings, Project Overview, Project Git, Files, Issues, and Rules.

Keep Linux window controls, native font rendering, and opaque dark/light surfaces native. Preserve existing Rune widget keys so `Scripts/rune-gallery.py` and `Scripts/test-rune-headless.py` continue to pass.

---

## Intentional Platform Exclusions

These remain Mac-specific and are **out of scope** for Round 2:
- macOS traffic lights and Liquid Glass translucency
- System accent color customization and Apple app bundle / PDF / HEIC icon loading
- Mac-only desktop Settings panes (`Permissions`, `iPhone Companion`)
- Fixture-disabled live actions (`New Session` and `Restart Session` in `--fixture` mode can differ in enabled state if deliberately locked in fixtures, though see Focus recovery button styling below)

---

## Round 2 Workstreams

### 1. Settings Shell & Grouped Form Controls
*References:* [Rune settings.rs](../core/flotilla-rune-mvp/src/ui/settings.rs) · [Mac SettingsView.swift](../Flotilla/Features/Settings/SettingsView.swift)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Sidebar tab icons | Colored rounded-square icon tiles (`24×24` style) beside every tab label | Text-only rows in a flat list | Add rounded-square tinted icon badges to each Settings tab (`General`, `Appearance`, `Sessions`, `Terminal`, `Git & Worktrees`, `Notifications`, `Agents`). |
| Section headers | Orange icon + section title above grouped cards (`Worktrees`, `Sidebar`, etc.) | Plain ungrouped headings | Render section headers with matching icon + accent/primary hierarchy above each grouped card. |
| Grouped form rows | Rounded dark/light card containers with hairline row dividers, right-aligned controls, and muted explanatory footers | Full-width raw text fields stacked directly on the pane without cards or footers | Wrap related settings rows in grouped panel cards with hairline internal dividers and muted explanatory subtext. |
| Directory & toggle controls | Right-aligned path summary + `Choose…` button; capsule toggle switch | Wide text input without folder chooser; small rectangular `Off` text button | Add folder-picker `Choose…` button alongside path inputs and render pill-shaped toggle switches (`On`/`Off` track + thumb). |

---

### 2. Project Tools Return Bar & Shared Chrome
*References:* [Rune project_git.rs](../core/flotilla-rune-mvp/src/ui/project_git.rs) · [project_files.rs](../core/flotilla-rune-mvp/src/ui/project_files.rs) · [project_issues.rs](../core/flotilla-rune-mvp/src/ui/project_issues.rs) · [project_knowledge.rs](../core/flotilla-rune-mvp/src/ui/project_knowledge.rs) · [Mac ProjectGitView.swift](../Flotilla/Features/Projects/ProjectGitView.swift) · [FileBrowserView.swift](../Flotilla/Features/FileBrowser/FileBrowserView.swift)

| Surface | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Shared return bar | `< Overview / Project Name / Tool` breadcrumb strip with active accent indicator at top of every tool | Omitted in `Files`, `Issues`, and `Rules`; replaced by a `Project Overview` pill in `Project Git` | Extract and render a shared `< Overview / Project / Tool` return bar across `Project Git`, `Files`, `Issues`, `Skills`, and `Rules`. |
| Project Git header & tabs | Full-width underlined `Changes` and `Commits` tabs, checkout selector on left, `Push` / `Create PR` / refresh on right | Left-aligned small pills (`Scope`, `Changes`, `Commits`) and `Refresh` on right | Align `Project Git` tabs to full-width underlined tab segments (`Changes`, `Commits`) with checkout pill on the left and action buttons on the right. |
| Files pane headers | Sidebar header shows root folder + `+` / refresh icon buttons; right header shows file icon, name/path, `Open in App`, `Preview \| Edit`, `Save` | Left header shows `Files`, `New File…`, `Refresh` text buttons; empty right pane shows only placeholder text | Match icon-led sidebar toolbar (`+` / refresh) and consistent right-pane file header chrome. |
| Issues filter & empty state | Full-width `Search open issues` bar above a centered segmented pill (`All \| No Session \| Has Session`); centered error/empty icon state | Inline search + `All \| Unassigned \| With Sessions` chips in a single row; top-left plain error text | Move segmented filter (`All \| No Session \| Has Session`) below full-width search and add centered warning/empty icon state. |
| Skills & Rules header | Segmented scope control (`All \| Global \| Project`) + sort dropdown + `+ Add Template` menu | Plain button chips (`All`, `Project`, `Global`, `Sort by Name`) and no empty/error icon state | Group scope pills into a segmented control, pair with a compact sort button, and align error/empty state styling. |

---

### 3. New Session Launcher
*References:* [Rune create.rs](../core/flotilla-rune-mvp/src/ui/create.rs) · [Mac CreateSessionView.swift](../Flotilla/Features/CreateSession/CreateSessionView.swift) · [TilesDesign.swift](../Flotilla/Features/CreateSession/TilesDesign.swift)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Goal & attachments | Borderless goal input (`Describe the outcome... @ project / agent`) with `# From Issue...` row beneath; attachments appear only when added (`⌘V paste image`) | Bordered goal text box + permanent full-width `Attach file or image path...` input box and `Attach` / `Paste Image` buttons | Soften or remove the heavy goal border, keep `# From Issue…` directly under the goal, and replace the permanent path text box with compact trigger chips or revealed attachment strip + footer hint. |
| Bottom 3-tile controls | `Workspace`: compact project dropdown + `Checkout \| Worktree` segment. `Agent`: 5 provider squares + side-by-side `Model` & `Effort` capsules. `Launch`: path summary + CLI preview + `Plan` pill | `Workspace`: raw path input box below workspace pill. `Agent`: full-width stacked `Model · Default` and `Effort · Default` rows | Place `Model` and `Effort` capsules side-by-side, collapse raw workspace path into a secondary/editable detail when needed, and align tile density. |
| Primary CTA & hints | Solid orange filled `Launch ↩` button + `Launch & Stay ⇧⌘↩` + left-aligned keyboard shortcut legend | Outlined dark `Launch` button with orange border; no shortcut hints | Use solid orange primary fill on `Launch` and add subtle keyboard shortcut hints in the footer. |

---

### 4. Board Cards
*References:* [Rune board.rs](../core/flotilla-rune-mvp/src/ui/board.rs) · [Mac KanbanCard.swift](../Flotilla/Features/Projects/KanbanCard.swift)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Card surface & border | Subtle neutral border with a soft top status-colored tint/glow behind the provider row | Flat dark card fill with a 1 px full-perimeter status-colored border | Replace full-perimeter colored border with neutral border + top status-colored gradient/tint band. |
| Status pill & branch | Status pill includes status icon (`gear`, `lock`, `check`) inside tinted capsule; branch prefixed by git-branch icon | Status pill shows plain dot + text; branch is plain monospace text | Add status icon inside the card status pill and prefix branch name with the git-branch glyph. |

---

### 5. Home, Project Overview & Project Identity
*References:* [Rune home.rs](../core/flotilla-rune-mvp/src/ui/home.rs) · [project_overview.rs](../core/flotilla-rune-mvp/src/ui/project_overview.rs) · [Mac HomeProjectsEmptyState.swift](../Flotilla/Features/Home/HomeProjectsEmptyState.swift) · [HomeProjectCard.swift](../Flotilla/Features/Home/HomeProjectCard.swift)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Empty Home card | Orange `YOUR WORK STARTS HERE` kicker above heading; tilted dashed-frame folder-plus illustration on right | No kicker; flat rounded-square plain folder icon on right | Add `YOUR WORK STARTS HERE` kicker and tilted layered folder-plus illustration. |
| Project identity trigger | Subtle edit pencil badge overlaid on the project avatar icon (both Home card and Overview masthead) | Prominent `Edit project identity` pill button inside the card/masthead | Move edit affordance to a hover/overlay pencil badge on the project avatar (keeping `project-identity` accessible via click and context menu). |
| Overview timeline & context | Light timeline rows with single-accent hero row for active session; lightweight worktree rows in Context column | Heavy bordered cards for every timeline item (`NEEDS YOU`, `EARLIER`) and every worktree row in Context | Lighten timeline rows and right-hand Context worktree rows to quiet list items separated by subtle spacing/hairlines instead of individual dark cards. |
| Greeting display name | Uses macOS full/first display name (`Niclas`) | Uses raw OS username (`niclasfrey`) | Prefer display/full name when available, falling back to capitalized username. |

---

### 6. Navigator, Focus Bar & Overlays
*References:* [Rune sidebar.rs](../core/flotilla-rune-mvp/src/ui/sidebar.rs) · [session.rs](../core/flotilla-rune-mvp/src/ui/session.rs) · [handoff.rs](../core/flotilla-rune-mvp/src/ui/handoff.rs) · [palette.rs](../core/flotilla-rune-mvp/src/ui/palette.rs)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Navigator project header | Single-line project mark + name + count | Two-line header showing truncated filesystem path under every project name | Remove the second filesystem-path line from Navigator project headers (keep path in tooltip / Overview masthead). |
| Navigator `+` button | Higher-contrast elevated circular `+` button | Darker, lower-contrast `+` circle | Raise fill/border/icon contrast on `new-session` button in both Dark and Light themes. |
| Focus recovery CTA | `Restart Session` uses solid orange primary button styling (when actionable) | Dimmed outline button in fixture mode | Match solid orange primary styling for actionable `Restart Session` (keeping disabled state legible when intentionally unavailable). |
| Handoff popover | Compact vertical list (`Running` header, current agent, divider, `Hand off to` destinations) | Larger boxed dialog with `Hand off conversation`, blue-outlined `Close` button, and 2-line description | Trim Handoff popover to a compact menu matching Mac's `Running` / `Hand off to` structure (dismiss on Escape or outside click). |
| Command Palette icons & selection | Color-coded blue icons on navigation commands; top enabled row (`New session`) highlighted cleanly with solid blue tint | Muted/monochrome icon styling; slightly grayer selection tint | Tint Command Palette navigation icons in accent blue and match Mac selection row contrast. |

---

## Round 2 Checklist

- [x] **Settings UI:** Add colored rounded-square tab icons, orange icon section headers, grouped card rows with footers, `Choose…` path button, and pill toggle switches.
- [x] **Project Tools chrome:** Add shared `< Overview / Project / Tool` return bar across all project tools; align `Project Git` underlined tabs, `Files` pane header, `Issues` segmented filter placement + empty/error icon, and `Rules`/`Skills` segmented controls. *Follow-ups landed December 8, 2026: Git `Create PR`, Files `Open in App` and Markdown `Preview | Edit`, Rules `+ Add Template`, the `project-knowledge-table` ledger, and the launcher paperclip.*
- [x] **New Session Launcher:** Soften goal border, clean up permanent attachment path box, place `Model`/`Effort` capsules side-by-side, fill primary `Launch` button in orange, and add footer shortcut hints.
- [x] **Board cards:** Replace full-perimeter status border with neutral border + top status-colored tint, and add status icons in pills + git-branch icon before branch names.
- [x] **Home & Project Overview:** Add `YOUR WORK STARTS HERE` kicker + tilted folder-plus graphic on Empty Home, replace `Edit project identity` pill buttons with avatar pencil badge, and lighten Project Overview timeline + worktree rows.
- [x] **Navigator, Focus & Overlays:** Remove project path subtitle from Navigator headers, raise `+` button contrast, compact the Handoff popover, and tint Command Palette navigation icons + selection row.
- [x] **Round 2 verification:** Re-run `cargo test`, `Scripts/rune-gallery.py --whole-window --compare` (Dark + Light + `wave1`/`wave2` captures), `Scripts/test-rune-headless.py` on Linux, and visually inspect the updated paired screenshots.

  *December 8, 2026:* `cargo test` passes (56 tests); `Scripts/rune-gallery.py --whole-window --compare` passes for `baseline` and `baseline-light` with fresh Rune captures against the saved macOS references; `Scripts/test-rune-headless.py` passes on `flotilla-linux` (Ubuntu 24.04 arm64). `wave1`/`wave2` were not re-run: they need fresh paired macOS captures.
