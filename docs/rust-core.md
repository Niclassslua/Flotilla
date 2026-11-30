# Rust Core — Plan

Status: planned (2026-11-30). Nothing below is implemented yet.

## Goal

Move everything in Flotilla that is not UI into a portable Rust core, so Flotilla
can ship on Linux (first) and Windows (later) with a Rust UI, while the macOS app
keeps its SwiftUI front end on top of the same core.

Driver: concrete demand for a non-Mac build soon. The plan therefore builds a thin
vertical slice to a Linux MVP first, and ports breadth afterwards.

## Decisions

| Topic | Decision | Why |
|---|---|---|
| Core shape | **In-process library**, not a daemon | tmux already keeps sessions alive on macOS/Linux, Windows non-persistence is accepted, and headless isn't a goal. A daemon would add a second signed binary, lifecycle and protocol versioning for no current gain. The GPUI app links the crate directly; only the Mac pays for FFI (UniFFI). |
| API shape | **Commands in, events out**: `Core::send(Command)` plus an `Event` stream, all serde-serializable | Keeps the daemon door open: a later `flotillad` (multiplayer, headless) is a socket between the same two halves, with no UI change. |
| First non-Mac platform | **Linux** | tmux works there, so the existing persistence model carries over unchanged. |
| Windows | After the Linux MVP. Native ConPTY via `portable-pty`, hooks over named pipes, **sessions don't persist** across app restarts at first | No tmux on Windows; accepted trade-off. |
| Session persistence | **Keep tmux** on macOS and Linux | Existing, proven (`TmuxSessionWrapping`, `TmuxServerSupervisor`). |
| Non-Mac UI | **GPUI**, pending the M0 spike; fallback Iced or Slint | Decided on spike evidence, not up front. |
| Terminal emulation (Rust UI) | `alacritty_terminal` (Apache-2.0) | License-compatible with our MIT. Zed's `terminal_view` is GPL — don't copy from it. |
| Swift-side models | **`SessionKit` stays** as the Swift model package; the FFI bridge maps Rust types into it | SwiftUI views and the iOS companion keep their types; Mac cutover doesn't ripple through `Features/`. |
| iPhone companion | **Stays Swift, same protocol.** `CompanionHost` stays Mac-only, fed by core events | The phone only speaks the companion wire protocol (`CompanionKit` JSON models), never the core. |

## What the iPhone companion actually depends on

- `CompanionKit` has its own wire models (`CompanionSession`, `Messages`, `DiffModels`, `SessionTranscript`, …), encoded as JSON.
- From `SessionKit` it uses essentially three enums: `AgentKind`, `AgentEffort`, `SessionStatus`.
- `TranscriptKit` is imported by one `CompanionKit` file; the iOS app only mentions it in a comment.
- The Mac-side `CompanionHost` and its per-provider adapters translate app state into wire messages — the only companion code affected by the core moving to Rust.

Drift protection: a **JSON contract test** (M1). Rust serializes every
`AgentKind` / `AgentEffort` / `SessionStatus` / `Session` value into fixtures; a
Swift test decodes all of them and fails on any unknown case. This guards both the
Mac bridge and the companion against an enum case added on one side only.

A Rust companion host (so the phone can pair with a Linux machine) is optional and
late — see M5.

## Scope

Rough size today: ~24k lines in `Packages/`, ~10k in `Flotilla/Services/`, plus
`AppStore` (1.6k) — about 35k lines of non-UI Swift. `Flotilla/Features/` (~35k,
mostly SwiftUI) stays.

**Moves to Rust**

| Swift today | Rust module |
|---|---|
| `SessionKit` (models, `SessionStatusMachine`, branch naming) | `domain` |
| `TranscriptKit` (codecs, tool-call pairing), `HandoffService` | `transcript` |
| `GitKit` (git/gh CLI, diff parsing, graph layout, `WorktreePlanner`, CI status, commit attribution) | `git` |
| `AgentKit` (launch plans, model catalog) | `agents` |
| `HooksKit` (config writer, event receiver, screen heuristics) | `hooks` |
| `PersistenceKit` (GRDB, migrations v1–v18), `SettingsKit` | `store` |
| `ProcessKit`, `SessionProcessManager`, `TmuxSessionWrapping`, `TmuxServerSupervisor`, scrollback, metadata monitor | `runtime` |

**Stays Swift**

- All SwiftUI (`Features/`, `Components/`, `DesignSystem`)
- Platform glue: notifications, Dock badge, menu bar, keep-awake, protected-folder access, `AgentScreenshotMonitor`, speech, `ViewBridgeCrashGuard`
- `CompanionKit` and `CompanionHost` (until M5)
- `SessionKit` as the Swift model package (Mac UI + iOS); its logic (status machine etc.) moves to Rust
- `TerminalKit` / SwiftTerm on the Mac

## Layout

```
core/                       Cargo workspace
  flotilla-core/            one crate, modules: domain, transcript, git, agents, hooks, store, runtime
                            (split into crates only if compile times demand it)
  flotilla-ffi/             UniFFI surface → FlotillaCore.xcframework
apps/flotilla-gpui/         Linux (then Windows) UI
```

## Milestones

### M0 — Foundation and spikes

- `core/` workspace; `make core` builds a universal static lib + UniFFI Swift bindings into an xcframework, wired through `project.yml`.
- CI: `cargo test` on macOS and Linux.
- **Spike A — UniFFI under Swift 6:** Swift calls into Rust; Rust events land on the main actor without strict-concurrency workarounds leaking into app code.
- **Spike B — GPUI on Linux:** a window rendering an `alacritty_terminal` grid running `claude`, with input, resize, scrollback.

Exit: go/no-go on UniFFI and on GPUI (else pick Iced/Slint, with evidence).

### M1 — Pure logic

- Port: status machine, branch naming, models, transcript codecs + tool-call pairing, diff/graph parsing, `TerminalScreenHeuristic`.
- Golden tests reuse `FlotillaUnitTests/ProviderFixtures` and the transcript fixtures: same input, same output in Swift and Rust.
- JSON contract test (see above).
- The Mac app switches its codecs and status machine to Rust behind the existing types — the bridge is in production early.

Exit: Mac ships with Rust codecs and status machine; unit tests green.

### M2 — I/O services

- git/gh runner, worktree creation, agent launch plans, hook config writer, hook event receiver (Unix socket), tmux wrapper and supervisor, scrollback.
- `store`: `rusqlite` with exactly the GRDB v18 schema, so existing databases open unchanged. A test opens a real v18 file. Future migrations live in Rust only.

Exit: a Rust integration test on Linux creates a worktree session, launches `claude` in tmux, and observes hook-driven status transitions.

### M3 — Linux MVP (parallel with M4)

- GPUI app: sidebar (projects, sessions), create session, terminal, status badges, diff stats.
- Out of scope for MVP: Kanban, Home, CI, handoff, companion, file browser, command palette.
- Verify each provider on Linux (hook support, config/transcript paths) and record it in `docs/providers/`.

Exit: dogfooding on Linux.

### M4 — Mac cutover (parallel with M3)

- `AppStore` becomes an `@Observable` projection of core events.
- Replace `SessionProcessManager`, `HookCoordinator`, `HandoffService`, the GRDB repository and settings store with Rust, behind their existing protocols (`SessionRepository`, `GitServiceProtocol`, `PTYProcessProtocol`, `CommandRunning`, …).
- The bridge maps Rust types into `SessionKit` types; `CompanionHost` keeps working on core events.
- Delete each Swift implementation in the same PR that switches to its Rust replacement.

Exit: no Swift business logic left beyond platform glue; unit tests and targeted UI tests green.

### M5 — Breadth

- Linux: CI status, commit attribution, Kanban, handoff, file browser, the rest of the Mac feature set as demand dictates.
- Windows: ConPTY via `portable-pty`, hooks over named pipes, Windows provider paths, CI on Windows. Sessions don't persist across restarts.
- Optional, on demand: Rust companion host speaking the same protocol, so the phone can pair with Linux. Must be byte-compatible with the Swift side (Ed25519/X25519 handshake, ChaChaPoly channel, `FrameConnection` framing; Bonjour via `mdns-sd`), verified against test vectors generated from the Swift `CompanionKit` tests.

## Rules during the transition

- Once a module exists in Rust, new logic for it goes only there — never in both.
- Every swap goes behind an existing protocol; the Swift implementation is deleted in the same PR.
- `docs/providers/` stays the source of truth for provider integration, extended with Linux (and later Windows) paths.
- Pin GPUI to a git revision; it is pre-1.0 and churns.

## Risks

| Risk | Mitigation |
|---|---|
| GPUI API churn / gaps on Linux | Pinned revision; M0 spike is a hard gate with Iced/Slint as fallback |
| UniFFI vs Swift 6 strict concurrency | M0 Spike A; keep generated code behind the bridge, never in `Features/` |
| Double maintenance while both stacks exist | "Rust only once ported" rule; same-PR deletion; M3 and M4 in parallel to shorten the window |
| Existing user databases | Rust `store` opens GRDB v18 unchanged, tested against a real file |
| Swift/Rust model drift (incl. companion) | JSON contract test from M1 |
| Provider hooks behave differently on Linux/Windows | Per-provider verification recorded in `docs/providers/` |

## Later, not planned

- Daemon (`flotillad`) for headless/multiplayer — the command/event API makes it a transport change (see the multiplayer sharing requirements).
- iOS linking the Rust core directly.
