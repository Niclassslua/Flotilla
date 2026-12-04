# Flotilla desktop UI parity

**Status:** Proposed follow-up to the completed Linux MVP. The current macOS app is the product reference. Linux comes first, with the portable desktop UI intended for Windows once its platform dependencies are verified.

## Goal

A developer moving from Mac to Linux should recognize the window immediately and be able to create a worktree session, switch between agents, respond to a prompt, and review changes using the same mental model. Match the Mac’s compact visual hierarchy, command placement, labels, navigation, and keyboard behavior. Keep the terminal central and preserve its context while surrounding panels, sheets, and tools open and close.

The existing Rune MVP is the starting point. It has a live terminal, session lifecycle, fixtures, and a gallery. The current gallery compares a subset of controls in column-local coordinates and checks several Rune-specific sizes. Its passing result establishes an MVP baseline. The next comparison needs to account for the full shell, including the project tool rail and global bar. Use the live Mac app and the UI vocabulary to refresh the older MVP screen specs. [UI vocabulary](../ui-vocabulary.md) · [Linux acceptance](../linux-verification.md) · [Gallery implementation](../../Scripts/rune-gallery.py)

## What should match

| Area | Target |
| --- | --- |
| Layout and visual hierarchy | Same regions, order, alignment, density, panel widths, control placement, and behavior as space changes. Match the dark palette first, then verify every appearance mode the Mac exposes for the surface. |
| Interaction | Same commands and availability, navigation history, selection rules, focus order and return, context menus, confirmations, and error recovery. Use the platform’s shortcut conventions while preserving command intent and keeping terminal input chords available. |
| Session and terminal | Same status and waiting semantics, launch defaults, worktree choices, and visible lifecycle outcomes within platform capabilities. Verify selection, scrollback, input, clipboard, resize, and IME through real terminal workflows. |
| Platform differences | Keep native titlebar controls, file pickers, and OS integrations. Use the existing open font and icon assets for portable equivalents, and match the contrast and hierarchy of Liquid Glass with opaque surfaces. Document meaningful differences per surface, including Windows session persistence once its runtime is defined. |

## Implementation sequence

1. **Capture the Mac baseline.** Pin the Mac reference commit for each batch. Capture shell, Focus, New Session, and the session git sidebar first, using the same named fixture, selected item, logical content size, theme, and clock on both apps where supported. Record Mac-only controls, Linux gaps, and approved platform differences. Measure full content-area geometry, with OS-owned window chrome accounted for explicitly. Add compact and wide windows and HiDPI cases alongside the existing 1280 × 820 baseline. Cover empty, populated, long-name, loading, missing-tool, waiting, and failed states as applicable. Produce a checklist that identifies the Mac screen, Rune counterpart, scenarios, and completion evidence.
2. **Bring the shell and Focus into alignment.** Implement the persistent global bar, project tool rail, Navigator, detail column, and Focus session bar in Rune. Match search, project grouping, selection, back/forward, pane sizing, and inspector state. Wire each visible command to the corresponding workflow when that workflow is available. Verify moving between sessions and inspecting a diff preserves the intended terminal context. This phase delivers a recognizable daily workspace on top of the existing session runtime.
3. **Match the daily keyboard workflows.** Bring over the Workspace, Agent, and Launch tiles in New Session, then the command palette and session actions. Match draft defaults, validation, focus, cancellation, destructive confirmations, and post-action selection. Verify opening and closing overlays from a focused terminal, creating in a worktree, handling launch errors, restarting, and deleting with the same worktree choices as the Mac. Exercise native clipboard and IME plus terminal resizing while changing panel layout.
4. **Expand feature coverage in vertical slices.** Start with the session group bar, Grid, Board, and Needs You flows. Preserve the active group when changing presentation and use the Mac’s Grid membership behavior. Then cover the project workspace and Home, Git and review, Files, Issues, Skills and Rules, and Settings. Track CI, handoff, and other features that need service work in the same inventory. For each slice, deliver the working actions, state transitions, and error handling along with the UI. Capability-dependent controls should explain missing prerequisites where the Mac has a corresponding unavailable state.
5. **Validate the Windows path.** Before committing to full Windows delivery, build a fixture-driven Rune shell on Windows. Check rendering, resize and mixed DPI, focus, keyboard and IME, clipboard, accessibility, and packaging. Follow it with one live session through the Windows PTY and provider path. Record which macOS/Linux session recovery operations the Windows runtime can support and verify the resulting UI. Carry over the Linux layouts, command IDs, fixtures, and acceptance scenarios. Revisit toolkit choice only if a required behavior fails the spike and cannot be fixed within the toolkit.

## First Linux delivery

The release walkthrough is **find a project → launch an agent in a worktree → use the terminal → inspect changes → return to the same terminal → reopen the app and reattach**. Use an isolated profile, temporary Git repository, and scripted provider for repeatable runs. After that passes, repeat the path manually with one authenticated provider on the installed Linux build.

### Baseline deliverables

1. Capture empty, mixed-status, crashed, long-title, and many-project fleets on both apps. Add captures for New Session open, Focus with Changes open, and an operation error. Save screenshots and element bounds with the reference commit and capture settings. Use 1280 × 820 at 1× first, then capture the Mac’s compact layout and one HiDPI layout. Record the observed window limits before choosing the Linux limits.
2. Record the exact controls and states for each surface. A checklist row should identify the Mac view and ID, Rune widget key, fixture and start state, user action, resulting selection and focus, and screenshot or test evidence. Measure shell regions from the shared content origin so a missing rail or bar shows up even if the remaining controls align locally.
3. Inventory the Mac commands for these surfaces from `WorkspaceMenuCommands`, the shell, and the palette. Record enablement, focus contexts, terminal pass-through, and Linux binding in the same list. Start with New Session, navigator search, back/forward, command palette, terminal copy and paste, and Escape. Keep Rune’s existing `Ctrl+N`, `Ctrl+/`, and `Ctrl+Shift+C/V` as starting bindings. Test proposed changes with a focused shell and an agent TUI. [Mac workspace commands](../../Flotilla/App/WorkspaceMenuCommands.swift) · [Rune bindings](../../core/flotilla-rune-mvp/README.md)

### Assignment and integration order

| Slice | Start after | Parallel assignment |
| --- | --- | --- |
| **L1 · Mac reference** | Current checkout | Run alongside L2. Own the Mac captures, screen specs, and command inventory. |
| **L2 · Rune baseline and gallery** | Current checkout | Run alongside L1. Own the gallery scripts and Linux capture. Agree on the capture cases with L1 before comparing. |
| **L3 · Shell and Navigator** | L1’s shell and command handoff | Own shared Rune wiring. Publish the surface interfaces below so L4–L7 can start while shell polish continues. |
| **L4 · Focus and session actions** | L1’s Focus handoff and L3’s surface interfaces | Run alongside L5, L6, and L7. Coordinate the Changes toggle with L7. |
| **L5 · New Session** | L1’s launcher handoff and L3’s surface interfaces | Run alongside L4, L6, and L7. Provide the launch action that L6 will invoke. |
| **L6 · Command palette and focus** | L1’s command inventory and L3’s surface interfaces | Build the palette alongside L5. Verify the New Session transition after L5 is wired in. |
| **L7 · Session git sidebar** | L1’s Changes handoff and L3’s surface interfaces | Run alongside L4–L6. Verify drawer resize and focus with L4 after both are wired in. |
| **L8 · Installed Linux acceptance** | Integrated L2–L7 and completed L1 reference | Prepare the harness and CI alongside L3–L7. Run the release walkthrough after integration. The Windows fixture spike can run alongside L8 once the shell works with fixtures. |

Each slice is an assignment for one agent. Start each from the agreed reference, use isolated app profiles and test repos, and follow the repository’s branch rules. If agents share one checkout, give them disjoint files and keep shared edits with the integration owner. Queue a short integration patch where two slices need the same file. On completion, report changed files, the commands actually run, outcomes for each criterion, and any remaining dependency. Link the evidence to the slice.

The **L3 owner** sequences edits to Rune’s `main.rs`, `ui/mod.rs`, `api/mod.rs`, and `design/tokens.json` and owns the final composition. Feature agents work in their named modules and send proposed shared edits to that owner. The first handoff should state how a surface reads the selected project/session, dispatches an action, opens or dismisses an overlay, returns focus, and identifies results that belong to a prior session. Agree on stable widget keys and the fixture-to-screen mapping. Use existing types and callbacks where they suffice. Wire actual calls during integration so each agent can test its work through a normal app entry point.

The **L2 owner** coordinates changes to `Scripts/rune-gallery.py`, `Scripts/rune-gallery-mac.swift`, and common gallery fixtures. The **L8 owner** coordinates `Scripts/test-rune-headless.py` and the Linux CI job. Feature agents supply their scenarios and request any shared fixture changes through those owners.

### L1 · Mac reference

**Reference handoff.** Mac revision `fbabf39f0c7fdfd3b27634ece159f0ced3f414f7`. Start with [Shell and commands](mac-reference/shell-and-commands.md), then use the [capture index and acceptance decisions](mac-reference/README.md), [Focus](mac-reference/focus.md), [New Session](mac-reference/launcher.md), [Command Palette](mac-reference/palette.md), and [Changes](mac-reference/changes.md). The Changes checklist records a scope discrepancy for L7.

- **Task.** Capture the Mac cases above and record actual control order, focus, selection, commands, and availability per surface. Use the Ephemeral build for live inspection. Deliver the shell, Focus, launcher, command, and Changes checklists separately as they become usable.
- **Acceptance.** Each checklist identifies its reference commit, named fixture or test repo, initial state, action, outcome, and Mac accessibility ID where available. A second agent can reproduce the selected session and surface from the instructions. Record observed compact and HiDPI behavior and the screen-reader target or the decision still needed.
- **References.** [Project tool rail tests](../../FlotillaUITests/ProjectToolRailUITests.swift) · [Overlay dismissal tests](../../FlotillaUITests/OverlayDismissalUITests.swift) · [Git sidebar tests](../../FlotillaUITests/GitSidebarUITests.swift)

### L2 · Rune baseline and gallery

- **Task.** Capture the current Rune visual and behavior baseline before changing its shell. Extend the gallery to pair complete content areas, compare mapped controls from the common content origin, and include the selected surface and logical size in the result. Add new cases as their widget keys become available.
- **Acceptance.** Reproduce the current MVP gallery. Demonstrate that the expanded comparison exposes the missing global bar and tool rail. Show a separate record of approved native chrome differences. A missing capture or required control appears in the report. Keep numeric geometry as review evidence and leave visual approval to a reviewer.
- **Evidence.** [Capture procedure, baseline results, and native chrome record](desktop-ui-parity-gallery.md)

### L3 · Shell and Navigator

- **Handoff.** [L4–L7 shell interfaces and ownership](desktop-ui-parity-l3-handoff.md).
- **Evidence.** [Linux commands, gallery review and scenario results](desktop-ui-parity-l3-verification.md).
- **Task.** Own Rune’s root composition and `ui/sidebar.rs`. Add the global bar, project tool rail, Navigator, detail column, and banner stack. Keep selection, active project context, and history explicit. Match project collapse, search, and the pinned New Session action. List each later destination and record how its command will appear in the first delivery. Full Home and project tool content have their own assignments.
- **Acceptance.** Compare full-window pairs for empty, mixed, and dense fleets. Select a project and session, search, clear search, then go back and forward. Verify the detail column and project context on each step. Test project tool routing with a single-project selection and an ambiguous selection. In the running app, exercise the routes included in this delivery and verify deferred destinations follow their recorded availability. Confirm layout stays usable at the compact window size recorded in L1.

### L4 · Focus and session actions

- **Task.** Own Rune’s `ui/session.rs`. Align the session bar and wire rename, restart, restart fresh, and delete through existing lifecycle paths. Coordinate the drawer toggle with L7. Keep terminal attachment changes limited to what the workflow requires.
- **Acceptance.** Rename a session and see the updated name in the Navigator. Cycle between two live sessions, open and close Changes, resize the window, and send input to the original pane. Verify its PTY size updates and its agent launch counter stays at one. Exercise both worktree choices in Delete, cancellation, and recovery from an early provider exit in an isolated repo.

### L5 · New Session

- **Task.** Own Rune’s `ui/create.rs` and the shared draft changes needed for parity. Match the Workspace, Agent, and Launch tiles, field order, provider selection, defaults, worktree choices, and Launch and Stay. Preserve the draft during failed launches. Use an explicit distinction between launcher entry points for the empty-goal rule.
- **Acceptance.** Create a session in a new worktree and another in an existing checkout. Verify provider defaults, cancellation, a diagnosed launch failure with the draft preserved, and Launch and Stay keeping the launcher open. Launch a bare interactive session from the modal with an empty goal. Preserve the Mac Home composer’s own submission rule. [Mac launcher coverage](../../FlotillaUITests/CreateSessionUITests.swift) · [Rune draft](../../core/flotilla-core/src/present/draft.rs)

### L6 · Command palette and focus

- **Task.** Own the Rune palette UI. Use the L1 command inventory and L3 action wiring. Support filtering and keyboard selection for the commands in this delivery. Supply the overlay and focus behavior for integration in the shared key handler.
- **Acceptance.** From a focused terminal, open the palette, filter to a session, and navigate to it with the keyboard. Trigger New Session from the palette and verify focus follows it. Dismiss overlays with Escape and an outside click, verify focus returns to the originating control, and check that interior clicks keep them open. Verify ordinary terminal chords reach the pane when focus is in the terminal.

### L7 · Session git sidebar

- **Task.** Own Rune’s `ui/inspector.rs` and the Changes workflow. Match the drawer’s placement, toggle, width behavior, grouped files, and inline diff. Reuse shared Rust Git operations for stage, unstage, and discard. Submit the necessary service changes through L3. Bind async results to the initiating session and worktree.
- **Acceptance.** Use two distinguishable worktrees with staged, unstaged, and untracked changes. Switch sessions during a refresh and verify that the drawer uses the selected worktree. Stage and unstage a file, cancel a discard, then confirm one on a disposable change. Verify the file list and badge refresh, the other worktree is unaffected, and the same terminal pane is still usable. Branches, Log, and Checks have separate assignments below.

### L8 · Installed Linux acceptance

- **Task.** Add the combined workflow to the existing isolated Rune harness and wire in Rune’s behavioral checks in Linux CI. Package and install the integrated build on Ubuntu 24.04. Run the release walkthrough and document its results.
- **Acceptance.** Run the Rust core suite, Rune suite, and headless lifecycle harness. Verify focus, clipboard, IME, resize, and reattach on native X11 and Wayland. Complete the walkthrough in the installed app with a real provider and record the environment and version. Link reviewed gallery pairs, test output, and approved differences. Compare startup and terminal interaction with L2 using the same workload.
- **Linux verification commands**, from the repository root:

  ```sh
  cargo test --manifest-path core/Cargo.toml --locked -p flotilla-core
  cargo test --manifest-path core/Cargo.toml --locked -p flotilla-rune-mvp
  cargo build --manifest-path core/Cargo.toml --locked -p flotilla-rune-mvp
  python3 Scripts/test-rune-headless.py --binary core/target/debug/flotilla-rune-mvp
  Scripts/package-rune-deb.sh build/linux
  ```

## Subsequent assignments

These slices have bounded outcomes. Before assigning one, capture its current Mac behavior using the L1 checklist format and agree on any missing service commands. The shell integration owner continues to sequence shared edits.

| Slice | Depends on and can run alongside | Task and acceptance |
| --- | --- | --- |
| **Fleet scope and session group bar** | L3. Run alongside the Git sidebar follow-ups. | Match All, project, General, and smart-list scoping. Verify active group and membership survive a presentation switch. Publish the scope input for Grid and Board. |
| **Grid** | Fleet scope and L4. Run alongside Board. | Match picker, tile bars, add-all, dim, and sidebar membership toggling. Open multiple live panes. Verify input and resize reach the correct pane and focusing a tile preserves its session. |
| **Board and Needs You** | Fleet scope. Run alongside Grid. | Match lane grouping, card actions, and attention ordering. Verify legal drag transitions persist and a refused move leaves the session in its correct lane. Coordinate CI-derived attention with Checks. |
| **Git sidebar Branches and Log** | L7. Can run as two assignments in separate tab modules. | For Branches, verify listing and Mac-equivalent branch actions in an isolated repo. For Log, verify branch filtering, commit selection, and detail reload. Each tab keeps its worktree scope when changing sessions. |
| **Checks and CI** | L7 and a CI service contract. Run alongside Branches and Log. | Verify pending, passing, failing, and stale status from fixtures. Deliver a fix prompt only after the user initiates it. Check the same verdict appears in the drawer and session UI, and agree on the attention update with Board. |
| **Project workspace and Home** | L3 project navigation. Can run as two assignments with shared summary inputs. | Match the project overview’s feed and context links. Match Home’s project entry points and supported dashboard states. Verify both lead to the intended project and back returns to the originating surface. |
| **Project tools and review** | L3 tool routing. Files, Issues, and Skills/Rules can proceed independently from Project Git. Review depends on its diff and session delivery contract. | Assign Project Git, Files, Issues, Skills/Rules, and Review separately. Accept respectively on scoped history and changes, file open/save and error handling, linked issue launch, knowledge edit/save, and review comments delivered to the intended session. |
| **Settings and handoff** | L3. Settings and handoff can run independently. Handoff also needs its lifecycle contract. | Verify supported settings persist and take effect on reopen. For handoff, verify conversation continuity and recovery when the destination fails. |
| **Windows fixture spike and live session** | Fixture spike after L3 can overlap L8. Live session follows the spike and requires the Windows runtime. | Build the same shell from fixtures. Record rendering, mixed DPI, input, accessibility, and packaging results. Then launch a real session, verify PTY input/output, resize, exit and restart behavior, and record how runtime capabilities affect the UI. |

## Code ownership

- Start with Rune and the shared Rust core. Reuse shared session commands, snapshots, and existing presentation rules. When a new slice exposes duplicated rules for ordering, available actions, or state transitions, move those specific rules to the core and connect both callers. Keep drawing, view focus, and window management in each UI.
- Use `design/tokens.json` as the starting point for shared layout and appearance values. Audit actual SwiftUI and Rune token use before moving constants. Share values when they represent the same control or layout rule. Keep platform substitutions in the platform theme.
- Add platform boundaries as a slice needs them, such as PTY attachment, window actions, file pickers, and desktop integrations. Let the UI read runtime capabilities so it can present the available commands consistently across Linux and Windows.

## Acceptance for each slice

- **Visual review.** Extend the existing gallery to compare the same states at the same logical sizes. Include full-window pairs and use overlays and geometry to locate differences. Reuse the current two-point threshold as a review cue for comparable anchors. A reviewer signs off on appearance and records any approved difference. [Testing policy](../testing.md)
- **Behavior.** Use shared fixtures and stable Mac accessibility IDs and Rune widget keys. Use the headless harness for repeatable workflows and verify real focus, clipboard, IME, accessibility, and window behavior on native Linux. Run the core and Rune behavioral checks in Linux CI once wired in. Report matching commands, state, and focus outcomes independently of the visual review. [Rune harness](../../Scripts/test-rune-headless.py)
- **Terminal.** Run the shared terminal corpus, then exercise live input, copy and paste, resize, and reattach while navigating the shell. Include X11 and Wayland in the native Linux checks. For Grid, verify several simultaneous terminals stay usable. Compare launch time and resource use with the existing Rune MVP under the same scripted workload.
- **Regression evidence.** Demonstrate that the previous create, restart, reattach, delete, and recovery flows still pass. Every unresolved difference gets a concrete user impact and a decision. A slice is complete when its scenario results and reviewed gallery pairs are linked from its checklist.

## Decisions to confirm

- The proposed first delivery is one complete loop through the shell, Focus, New Session, and the session git sidebar. Grid and Board follow in the next delivery.
- Treat Windows as a compatibility target from the start. Run the first Windows feasibility check once the shared shell is in place, then schedule the live session check around the Windows runtime work.
- Agree on the Linux screen-reader acceptance target during baseline capture. Check what Rune exposes on the supported desktops, then record any gap alongside the keyboard and visible-focus checks.
