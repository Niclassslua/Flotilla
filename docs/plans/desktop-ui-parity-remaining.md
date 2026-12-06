# Flotilla Desktop UI Parity — Remaining Work Plan

**Context:** Commit `db02ef75` (*Implement Rune desktop UI parity (L1-L7)*) completed slices **L1–L7** of the original desktop-parity plan. This plan covers the remaining Linux work: **L8 (Installed Linux acceptance)**, **Subsequent assignments (S1–S8)**, and the parallel agent execution structure. Windows validation from the original desktop-parity plan is deferred for now.

## Parallel Execution Model

To let agents work concurrently without merge conflicts:

- **One integration owner (`S0`, paired with `S1`)** sequences all edits to shared shell/wiring files:
  - `core/flotilla-rune-mvp/src/main.rs`
  - `core/flotilla-rune-mvp/src/ui/mod.rs`
  - `core/flotilla-rune-mvp/src/ui/shell.rs`
  - `core/flotilla-rune-mvp/src/ui/sidebar.rs`
  - `core/flotilla-rune-mvp/src/api/mod.rs`
  - `design/tokens.json`
- **Feature agents work in disjoint modules** (new files under `core/flotilla-rune-mvp/src/ui/` and `core/flotilla-core/src/`) and submit small, explicit integration patches or handoff notes to `S0` when they need a toolbar button, rail route, or service message wired in.
- **Mac reference precedes each new UI slice** (per the original desktop-parity plan): `Agent B` captures the Mac Ephemeral behavior using the L1 checklist format (`docs/plans/mac-reference/README.md`) and agrees on any missing `flotilla-core` service contracts before feature agents implement UI against them.
- **Gallery & harness ownership:** `L8` (`Agent A`) owns `Scripts/test-rune-headless.py` and `.github/workflows/build.yml`; `Agent B` owns `Scripts/rune-gallery.py` case additions and `docs/plans/mac-reference/`.

## Execution Waves

```text
Wave 0 (Start immediately in parallel)
  ├── Agent A: L8 · Installed Linux acceptance, headless harness & CI
  ├── Agent B: Mac reference captures & service contracts (for S1–S8)
  └── Agent C: S0 (Shell integration owner) + S1 (Fleet scope & session group bar)

Wave 1 (Start after Agent B's relevant checklist + S1 scope handoff)
  ├── Agent D: S2 · Grid
  ├── Agent E: S3 · Board and Needs You
  ├── Agent F: S4 · Git sidebar: Branches and Log
  ├── Agent G: S5 · Checks and CI
  └── Agent H: S6 · Project workspace and Home

Wave 2 (Start after Agent B's relevant checklist + S0 route wiring)
  ├── Agent I: S7a · Project tools: Files, Issues, Skills/Rules
  ├── Agent J: S7b · Project tools: Project Git and Review
  └── Agent K: S8 · Settings and Session Handoff

Wave 3 (After Wave 1/2 integration)
  └── Agent A/C: Final integrated Linux acceptance, .deb release check & gallery sign-off
```

---

## Detailed Slice Specifications

### Wave 0

#### Agent A — `L8 · Installed Linux acceptance & CI`
- **Depends on:** Current `main` (`db02ef75`, L1–L7).
- **Owns:** `Scripts/test-rune-headless.py`, `.github/workflows/build.yml` (`core-linux` job), `docs/linux-verification.md`, and closing open L1/L2 sign-off items in `docs/plans/mac-reference/README.md` and `docs/plans/desktop-ui-parity-gallery.md`.
- **Tasks:**
  1. Extend `Scripts/test-rune-headless.py` to exercise L3–L7 flows: `global-bar` navigation/history (`Alt+Left`/`Alt+Right`), `project-tool-rail` enablement, Navigator search/collapse, `command-palette-modal` (`Ctrl+Shift+K`, filtering, keyboard selection, Escape/outside-click focus return), `create-session-modal` (Launch and Stay, empty-goal interactive launch), and `changes-inspector` (stage, unstage, discard cancel/confirm).
  2. Update `.github/workflows/build.yml` (`core-linux` job) to run `cargo test --locked -p flotilla-rune-mvp` and `python3 Scripts/test-rune-headless.py --binary ...`.
  3. Build and install the `.deb` on Ubuntu 24.04 (`Scripts/package-rune-deb.sh build/linux`), run the release walkthrough (*find project → launch agent in worktree → use terminal → inspect changes → return to same terminal → reopen app and reattach*) on native X11 and Wayland, and repeat manually with one authenticated provider.
  4. Verify focus, clipboard, IME, resize, and reattach on X11 and Wayland; compare startup and terminal interaction latency against the L2 baseline.
  5. Update `docs/linux-verification.md` with the post-L7 results, environment, and version, and record visual sign-off / Linux screen-reader acceptance decisions.
- **Acceptance:** `cargo test` (`flotilla-core` + `flotilla-rune-mvp`), `test-rune-headless.py`, `.deb` install, and native X11/Wayland + real-provider walkthroughs all pass and are documented.

#### Agent B — `Mac Reference & Service Contracts`
- **Depends on:** Current `main` (`db02ef75`).
- **Owns:** `docs/plans/mac-reference/` (new checklists + captures) and `Scripts/rune-gallery.py` case definitions.
- **Tasks:**
  1. Using the Ephemeral Mac build and the L1 checklist format (`docs/plans/mac-reference/README.md`), capture and document:
     - Batch 1 (unblocks Wave 1): Fleet scope & session group bar, Grid, Board & Needs You, Git sidebar Branches & Log, Checks & CI, Home & Project Overview.
     - Batch 2 (unblocks Wave 2): Project Git, Files, Issues, Skills/Rules, Review, Settings, and Session Handoff.
  2. For each surface, record Mac AX IDs, control order, keyboard shortcuts, empty/loading/error/unavailable states, and light/system appearance observations.
  3. Document required `flotilla-core` service contracts where Mac currently uses Swift-only services (e.g., `GhService` CI/Issues, file & knowledge editing, review comment delivery).
- **Acceptance:** Every slice in Waves 1–2 has a reproducible Mac checklist and fixture/gallery case definition before implementation begins.

#### Agent C — `S0 (Shell Integration Owner) + S1 (Fleet scope & session group bar)`
- **Depends on:** Current `main` (`db02ef75`); coordinates with Agent B's Batch 1 scope checklist.
- **Owns:** `core/flotilla-rune-mvp/src/main.rs`, `ui/mod.rs`, `ui/shell.rs`, `ui/sidebar.rs`, `api/mod.rs`, `core/flotilla-core/src/present/sidebar.rs`, `design/tokens.json`.
- **Tasks:**
  1. Implement `S1`: All, project, General, and smart-list scoping plus the session group bar. Ensure active group and membership survive presentation switches (Focus ↔ Grid ↔ Board).
  2. Publish the shared scope/presentation interface and stable widget keys for `S2` (Grid) and `S3` (Board).
  3. Act as `S0` integration owner: review and land small wiring patches from Waves 1–2 (enabling `show-grid`, `show-board`, `settings`, project tool routes, and inspector tabs in `shell.rs`, `ui/mod.rs`, and `main.rs`).
- **Acceptance:** Active group/scope persists across presentation switches; shared scope API is documented and wired; all Wave 1–2 routes integrate cleanly without regressions.

---

### Wave 1 (Disjoint UI Modules — Parallel)

#### Agent D — `S2 · Grid`
- **Depends on:** Agent B (Grid checklist) + Agent C (`S1` scope input).
- **Owns:** `core/flotilla-rune-mvp/src/ui/grid.rs` (new).
- **Tasks:** Implement Grid picker, tile bars, add-all, dim, and sidebar membership toggling. Support multiple live terminal panes, ensuring keyboard input and resize events route to the focused pane and focusing a tile preserves its session. Submit `show-grid` enablement patch to `S0`.
- **Acceptance:** Multiple live panes render, resize, and receive input independently; Grid membership persists across presentation switches.

#### Agent E — `S3 · Board and Needs You`
- **Depends on:** Agent B (Board & Needs You checklist) + Agent C (`S1` scope input).
- **Owns:** `core/flotilla-rune-mvp/src/ui/board.rs` (new) and attention-ordering logic.
- **Tasks:** Implement lane grouping, card actions, legal drag transitions, and Needs You attention ordering. Verify legal drag transitions persist via `SessionStatusMachine` and refused moves leave the session in its original lane. Coordinate CI-derived attention hook with `S5` (Agent G). Submit `show-board` enablement patch to `S0`.
- **Acceptance:** Legal and illegal lane transitions behave identically to Mac; Needs You ordering matches Mac and integrates CI attention.

#### Agent F — `S4 · Git sidebar: Branches and Log`
- **Depends on:** Agent B (Branches & Log checklist).
- **Owns:** `core/flotilla-rune-mvp/src/ui/inspector_branches.rs`, `core/flotilla-rune-mvp/src/ui/inspector_log.rs` (new), and branch/log helpers in `core/flotilla-core/src/git/commands.rs`.
- **Tasks:** Implement Branches tab (listing and Mac-equivalent branch actions in an isolated repo) and Log tab (branch filtering, commit selection, detail reload). Preserve worktree scope when switching sessions during async loads. Submit tab-switcher patch for `inspector.rs` to `S0`.
- **Acceptance:** Both tabs keep worktree scope across session switches and pass isolated-repo Git action tests.

#### Agent G — `S5 · Checks and CI`
- **Depends on:** Agent B (Checks & CI checklist + service contract).
- **Owns:** `core/flotilla-core/src/ci/` (new) and `core/flotilla-rune-mvp/src/ui/inspector_checks.rs` (new).
- **Tasks:** Implement `gh` CI status polling and fixture support (pending, passing, failing, stale). Surface the same verdict in the inspector Checks tab and session UI, deliver a fix prompt **only** after explicit user click, and expose attention state to `S3` (Agent E).
- **Acceptance:** Pending/passing/failing/stale states render accurately from fixtures; fix prompt never auto-fires; verdict matches across drawer, session UI, and Needs You.

#### Agent H — `S6 · Project workspace and Home`
- **Depends on:** Agent B (Home & Project Overview checklist).
- **Owns:** `core/flotilla-rune-mvp/src/ui/home.rs`, `core/flotilla-rune-mvp/src/ui/project_overview.rs` (new).
- **Tasks:** Implement full Home dashboard (project entry points, activity stats, supported empty/populated dashboard states) and Project Overview (feed and context links). Verify navigation leads to the intended project and Back returns to the originating surface.
- **Acceptance:** Home and Project Overview match Mac layout/navigation and preserve workspace history.

---

### Wave 2 (Disjoint Project Tool & Settings Modules — Parallel)

#### Agent I — `S7a · Project tools: Files, Issues, Skills/Rules`
- **Depends on:** Agent B (Batch 2 checklists).
- **Owns:** `core/flotilla-rune-mvp/src/ui/project_files.rs`, `project_issues.rs`, `project_knowledge.rs` (new), plus supporting `core/flotilla-core/src/` helpers.
- **Tasks:** Implement Files (tree, open/save, read/write error handling), Issues (open issues via `gh`, detail view, linked-issue session launch), and Skills/Rules (knowledge edit/save). Submit rail-route wiring patch to `S0`.
- **Acceptance:** Each tool opens scoped to the active project, handles missing-tool/IO errors gracefully, and persists edits / launches linked sessions.

#### Agent J — `S7b · Project tools: Project Git and Review`
- **Depends on:** Agent B (Batch 2 checklists).
- **Owns:** `core/flotilla-rune-mvp/src/ui/project_git.rs`, `core/flotilla-rune-mvp/src/ui/review.rs` (new).
- **Tasks:** Implement Project Git (project-scoped history and changes) and Review (diff view + delivering review comments to the intended live session). Submit rail-route wiring patch to `S0`.
- **Acceptance:** Project Git scopes to the selected project; Review comments deliver reliably to the target session's PTY.

#### Agent K — `S8 · Settings and Session Handoff`
- **Depends on:** Agent B (Batch 2 checklists).
- **Owns:** `core/flotilla-rune-mvp/src/ui/settings.rs`, `core/flotilla-rune-mvp/src/ui/handoff.rs` (new), wired to `core/flotilla-core/src/settings.rs` and `core/flotilla-core/src/transcript/`.
- **Tasks:** Implement Settings UI (persisting supported settings and applying on reopen) and Session Handoff UI + probation/rollback lifecycle integration across supported agents. Submit `settings` toolbar and session handoff menu patches to `S0`.
- **Acceptance:** Supported settings persist across restarts; Handoff preserves conversation continuity and rolls back cleanly if the destination fails during probation.
