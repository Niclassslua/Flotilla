# Workstream 2: Rune session state and lifecycle

## Outcome

Make Rune a live projection of the shared Rust session state, with reliable status and user-invoked restart, reattach, and deletion. Keep a single owner for session state, selection, and commands.

## Starting point and boundary

Rune currently owns a `SessionEngine` directly in `core/flotilla-rune-mvp/src/main.rs`, loads persisted records, and performs a short startup-exit check. `core/flotilla-core/src/core.rs` also exposes commands, snapshots, and events through a worker-owned `Core`. Inspect their actual ordering and error semantics before choosing or changing the integration; do not claim that a snapshot plus subscription or terminal stream is race-free without proving it.

Agree with the terminal owner on session identity, tmux attachment details, focus, resize, detach, errors, and ownership. Only this stream integrates the terminal into the Rune application and owns changes to central session state and UI actions.

## Steps

1. Inventory current create, selection, refresh, status, scrollback, and diff paths. Define startup and shutdown ownership, command completion/error behavior, and how selection remains keyed by session ID through refreshes.
2. Integrate the appropriate core command/event and snapshot boundary. Deliver UI updates on Rune's UI thread, keep subprocess and Git work off it, and ensure a snapshot/event handoff cannot lose a state change. Add or adjust shared-core APIs only where the existing contract is insufficient.
3. Observe hooks, process exits, status and waiting reasons while Rune runs. On reopening, restore observation and reattach to live sessions without silently starting a duplicate process. Preserve IDs, timestamps, unreadable records, and saved data on failures.
4. Add explicit restart, reattach, and delete actions with understandable progress and errors. Preserve the core's resume-versus-fresh distinction and worktree cleanup policy; make any destructive choice explicit in the UI. A failure to launch must not masquerade as a successful session.
5. Integrate the terminal component once its interface and first scripted gate are ready. Keep Git-diff loading and its error state independent from session and terminal errors.

## Acceptance

- Scripted lifecycle: create → running → hook-driven waiting/review → restart or reattach → delete, with the expected record and tmux pane at each step.
- Restarting Rune preserves identity and selection behavior; a missing binary, dead pane, unavailable tmux, storage error, and failed deletion each produce visible, accurate outcomes without losing unrelated sessions.
- Focus and search shortcuts still work, and selection survives a status refresh. Verify core restart and Codex Plan behavior separately with a real provider before claiming those flows accepted.
- Required `core/` locked checks pass; add focused behavioral tests for state ordering, error propagation, and lifecycle changes. Use the existing testing policy rather than styling snapshots.

## Ownership

This is the sole integration owner for Rune session state and central UI actions. Coordinate shared-core changes with the terminal and test owners. Keep the root `Cargo.lock` edit untouched until its separate reconciliation is authorized.
