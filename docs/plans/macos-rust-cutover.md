# Workstream 4: Mac Rust cutover planning

## Outcome

Produce a reviewable, sequenced plan for moving the Mac from Swift orchestration over Rust leaf services to an event-driven core owner, while preserving the existing SwiftUI and companion behavior. This workstream starts as an audit and design exercise; implementation follows approved slice boundaries.

## Starting point

The Mac already uses Rust for substantial logic and services. For example, `GRDBSessionRepository` is an adapter over `RustSessionRepositoryBridge`, while `AppStore`, `SessionProcessManager`, and `HookCoordinator` still own orchestration. `Core` in `core/flotilla-core/src/core.rs` exposes a worker, commands, snapshots, and events. The desired M4 end state and compatibility gates are in `docs/rust-core.md` and `docs/rust-core-sessions.md`.

## Steps

1. Inventory current writers and owners for session/project state, database and settings, processes and tmux, hooks, status, metadata, scrollback, Git/worktrees, handoff, and companion commands. Distinguish Rust-backed leaf calls from Swift-owned lifecycle decisions.
2. Map each user-visible command and side effect to the existing core boundary. Identify missing command results, snapshot/event ordering, cancellation, terminal streams, errors, and companion behavior; validate contracts in code and tests rather than assuming the types are sufficient.
3. Define migration slices and ordering. Each slice must name its authoritative writer, adapter, parity and failure tests, rollback path, and any data-compatibility gate. Preserve UserDefaults and iOS dependencies unless an explicit migration is justified.
4. Plan companion and terminal integration: commands, permissions, transcripts, reattach, notifications, and SwiftTerm's input/output and resize contracts. Identify the tests and manual checks that prove each remains intact.
5. Produce a dependency graph and implementation-ready tasks that can run alongside Linux work without editing the same core interface. Reserve shared-core interface changes for coordinated integration with the Rune session owner.

## Deliverables and acceptance

- An ownership table with concrete files and callers, a gap list, a proposed slice order, and explicit rollback/data-safety gates.
- A test matrix covering historical databases, lifecycle failures, Mac UI and accessibility contracts, companion pairing/commands/transcripts, and Apple Silicon Debug, Release, archive, and iOS builds as applicable.
- A reviewed first implementation slice with a clear single-writer rule and no reliance on running both stacks as writers of the same session or database.
- No production cutover or deletion of Swift implementations in this planning stream. Follow the repository's no-new-branches and mandatory reinstall rules when implementation commits later affect the Mac app.
