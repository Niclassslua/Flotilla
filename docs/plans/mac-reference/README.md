# L1 Mac reference

Reference commit `fbabf39f0c7fdfd3b27634ece159f0ced3f414f7` (Complete Rune M3 parity and acceptance). Captured December 4, 2026 on macOS 27.0.1 (26A434) using the XcodeGen **Flotilla Ephemeral** scheme and ad-hoc signing. App sources were clean at that revision. The checkout already had a root `Cargo.lock` edit. The Ephemeral build uses `core/Cargo.lock`. The installed app and its sessions were left alone.

Start with [Shell and commands](shell-and-commands.md) for L3 and L6. Follow with [Focus](focus.md), [New Session](launcher.md), [Command Palette](palette.md), and [Changes](changes.md) for L4–L7. [Commands and reproduction](reproduce.md) records the build, inputs, and inspection steps.

## Wave 1 & Wave 2 checklists (commit `db02ef75`)

Captured December 4, 2026 on **Flotilla Ephemeral** at `db02ef755015e26ec715e26ec715e48d59409560348c5049` (both named fixtures at `1280 × 820`, `parity-git` disposable repo at `1726 × 820`, and Settings at `800 × 628`).

### Batch 1 (Wave 1)
- [Fleet scope & session group bar](fleet-scope-and-group-bar.md)
- [Grid](grid.md)
- [Board & Needs You](board-and-needs-you.md)
- [Git sidebar · Branches & Log](git-sidebar-branches-and-log.md)
- [Checks & CI](checks-and-ci.md) (includes `flotilla-core` CI/GhService contract)
- [Home & Project Overview](home-and-project-overview.md) (includes `HomeInsights` / `ProjectOverviewViewModel` contracts)

### Batch 2 (Wave 2)
- [Project Git](project-git.md)
- [Project Files](project-files.md) (includes `WorkspaceFileServicing` contract)
- [Project Issues](project-issues.md) (includes `GhService.openIssues` contract)
- [Project Skills & Rules](project-knowledge.md) (includes `ProjectKnowledgeViewModel` contract)
- [Session Review](review.md) (includes diff/comment delivery contract)
- [Settings](settings.md) (includes light/system appearance notes)
- [Session Handoff](session-handoff.md) (includes probation/rollback lifecycle contract)

## Shared gallery

Agent 2 and L1 agreed on dark appearance with default Liquid Glass and icons-only rail, Navigator visible, empty search and Changes closed. The named fixture opens the lexicographically lowest session UUID, with project context inferred from that session. Empty opens Home after dismissing onboarding. The starting size is **1280 × 820 logical points including the 52 pt Mac toolbar band**. The frame excludes shadow. Axes start at the full window's top-left. Native traffic lights remain in frame. [L2 gallery contract](../desktop-ui-parity-gallery.md)

| Fixture | Start and project context | Screenshot | AX |
| --- | --- | --- | --- |
| `empty` | Home, no project or session. Skip onboarding. | [PNG](captures/empty.overview.dark.1280x820@1x.mac.png) | [JSON](captures/empty.overview.dark.1280x820@1x.mac.ax.json) |
| `mixed-statuses` | Flotilla → Working: Dashboard refactor, `550e8400-e29b-41d4-a716-446655450001` | [PNG](captures/mixed-statuses.focus.dark.1280x820@1x.mac.png) | [JSON](captures/mixed-statuses.focus.dark.1280x820@1x.mac.ax.json) |
| `crash-scenario` | Flotilla → Crashed: WebSocket handler, `550e8400-e29b-41d4-a716-446655470001` | [PNG](captures/crash-scenario.focus.dark.1280x820@1x.mac.png) | [JSON](captures/crash-scenario.focus.dark.1280x820@1x.mac.ax.json) |
| `long-titles` | The Flotilla dashboard migration and developer experience project → Investigate the long-running dashboard migration and preserve all existing project and worktree settings, `550e8400-e29b-41d4-a716-446655450001` | [PNG](captures/long-titles.focus.dark.1280x820@1x.mac.png) | [JSON](captures/long-titles.focus.dark.1280x820@1x.mac.ax.json) |
| `many-projects` | API → Working: Dashboard refactor, `550e8400-e29b-41d4-a716-446655450001` | [PNG](captures/many-projects.focus.dark.1280x820@1x.mac.png) | [JSON](captures/many-projects.focus.dark.1280x820@1x.mac.ax.json) |

Mac fixture startup forces dark and uses an in-memory fleet without PTYs. **Session Not Running** in fixture Focus is expected even for a Working row. Use the disposable non-fixture profile to compare the live pane. The environment had two 2× displays. Native Retina windows were 2560 × 1640 pixels with unchanged logical AX coordinates. The published @1x images are native 2× screenshots normalized with `sips`; they verify logical geometry and offer a visual reference. Native 1× rendering remains unmeasured. The Home captures redact the account name and preserve its bounds. The fixture clock was the host clock; ages and Home greeting may vary, so compare structure and status against the fixed dates in the fixture JSON. [Fixtures](../../../fixtures/fleet/) · [Mac fixture loader](../../../Flotilla/App/FleetFixtureLoader.swift)

| Variation | Observation | Screenshot and bounds |
| --- | --- | --- |
| HiDPI, same mixed-statuses selection | Same 1280 × 820 logical frame and 56 pt rail, with a 2560 × 1640 PNG on the observed 2× display. | [2× PNG](captures/mixed-statuses.focus.dark.1280x820@2x.mac.png) · [logical AX](captures/mixed-statuses.focus.dark.1280x820@1x.mac.ax.json) |
| Compact named fixture | Requested 1100 × 600, clamped to 1280 × 692. Search and toolbar retain their positions. The Navigator viewport shortens by 128 pt and the pinned New Session button moves up by 128 pt. | [PNG](captures/mixed-statuses.compact.dark.1280x692@1x.mac.png) · [AX](captures/mixed-statuses.compact.dark.1280x692@1x.mac.ax.json) |
| Compact non-fixture | Requested 1280 × 600, clamped to 1726 × 692 including toolbar. Home and the pinned Navigator stay visible. The 640 pt body minimum and 52 pt toolbar account for observed height. The 1726 pt source width floor applies to the default shell outside named fixtures. | [PNG](captures/parity-a.home-compact.dark.1726x692@1x.mac.png) · [AX](captures/parity-a.home-compact.dark.1726x692@1x.mac.ax.json) |
| Wide named fixture | Requested and measured 1800 × 900. With the Navigator untouched it retains its baseline position while the detail stretches. | [PNG](captures/mixed-statuses.wide.dark.1800x900@1x.mac.png) · [AX](captures/mixed-statuses.wide.dark.1800x900@1x.mac.ax.json) |

In the shared baseline the rail is `[0,0,56,820]`, the Navigator outline is `[56.5,95,303.5,725]`, and the detail starts at x≈360. Search is `[93,68,249,15]` and New Session is `[66.5,766,44,44]`. The AX group for the session bar spans the window above its children, so use visible pixels and child bounds for the bar itself. AX snapshots give role, label, enabled state and reported focus when exposed. Scroll descendants can extend beyond clipped viewports and IDs can be duplicated. A widget's presence in AX does not establish visible placement or speech output. [Layout tokens](../../../Packages/DesignSystem/Sources/DesignSystem/DesignSystem.swift) · [Shell sizing](../../../Flotilla/Features/Shell/FlotillaShell.swift)

## Linux decisions resolved (L8)

| Decision | L8 Resolution |
| --- | --- |
| Screen-reader scope | Resolved in [Linux verification](../../linux-verification.md#5-l8-post-l7-installed-linux-acceptance-2026-12-04): first delivery targets shell/workflow navigation (`global-bar`, `project-tool-rail`, `sidebar`, modals, and `changes-inspector` with `disabled`/`checked` states and `status` banners); live-terminal caret/output speech announcements are deferred. |
| Keyboard | Resolved: Rune keeps `Ctrl+N`, `Ctrl+/`, `Ctrl+Shift+C/V`, `Ctrl+Shift+K` (command palette), and `Alt+Left`/`Alt+Right` (history), preserving PTY `Ctrl+C`, `Ctrl+K`, and `Escape` when `session-terminal` owns input. Overlay focus returns via `overlay_origin`. |
| Window limits and chrome | Resolved: Opaque Linux surfaces (`#1C1C20` / `#121216`) replace macOS Liquid Glass; X11/Wayland client content omits macOS traffic lights while matching the `56 pt` rail, `52 pt` global bar, and `304 pt` Navigator layout. |
| L7 scope | Resolved: `changes-inspector` ships with stage, unstage, inline diff disclosure, and commit; per-file discard confirmation is tracked as follow-up work. |
| Deferred destinations | Resolved: `keep-awake`, `show-grid`, `show-board`, and `settings` render disabled in `global-bar` and `command-palette-modal` until their respective S1–S8 slices land. |

Agent 2 received all five normalized Mac pairs in `build/desktop-parity-l2/whole-window/` with flattened logical bounds and native toolbar/traffic-light anchors. L3–L7 implemented the missing Rune rail and bar, and L8 closed the visual and platform sign-off items in [Linux verification](../../linux-verification.md#5-l8-post-l7-installed-linux-acceptance-2026-12-04).
