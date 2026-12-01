# Workstream 3: Linux test harness and acceptance

## Outcome

Make Linux MVP verification repeatable in the Ubuntu VM, with isolated state and scripted agents, and turn the final real-provider check into a recorded acceptance procedure.

## Boundaries

Own test fixtures, harnesses, and verification documentation. Agree with the session-state and terminal owners on identifiers and a small set of stable interaction contracts; do not make competing changes to Rune application state or shared-core APIs. Coordinate access to the single VM desktop and VNC display.

## Steps

1. Inventory existing tests and fixtures, including `core/flotilla-core/tests/`, `FlotillaUnitTests/RuntimeFixtures/`, `FlotillaUnitTests/SessionFixtures/`, and Rune's preserved fleet fixtures. Verify the terminal corpus referenced by `docs/rust-core-linux.md` actually exists before relying on it; fill only the gaps needed by the acceptance flows.
2. Create temporary profiles, a dedicated tmux socket per run, temporary Git repositories, and scripted agents. Ensure cleanup runs on failure and never touches the user's real sessions or default tmux server.
3. Cover create and actual process launch, persisted reload and selection, status/waiting updates, terminal input/output and resize, reattach, restart, deletion, and staged/unstaged/untracked diff. Include missing executable, early exit, inaccessible storage, unavailable tmux, Git failure, and interrupted operations.
4. Cover Ctrl+N, Ctrl+W, Ctrl+/, Escape, and terminal focus through stable behavioral assertions. Use Rune's headless facilities where they actually exercise the contract; use the VM desktop for native terminal, focus, and platform behavior.
5. Investigate the observed intermittent Ubuntu tmux test where a dead pane had no exit status. Preserve logs, tmux version, and reproduction conditions; determine whether the cause is test isolation, tmux behavior, or a core defect before changing assertions.
6. Document a separate real-provider test, including provider versions, trust and permission prompts, output, resize, reattach, and cleanup. Run it only with an isolated profile and without automatically accepting prompts.

## Acceptance

- A new contributor can run the scripted suite without a logged-in provider or access to personal session data; every test leaves no owned process or tmux server behind.
- Failures identify the failed behavior and retain actionable diagnostics. The intermittent tmux issue is fixed or recorded with a reproducible limitation; a single passing retry is not treated as a diagnosis.
- From `core/`, `cargo check --locked -p flotilla-rune-mvp` and `cargo test --locked -p flotilla-core` pass. The Ubuntu UI workflow proves the scripted end-to-end checkpoint, and a separate real-provider result is recorded.
- Linux distribution, architecture, tmux/git versions, display system, and any unverified paths are recorded with the results.
