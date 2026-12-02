# Rust Core — Plan

Status: proposed (2026-11-30). Nothing below is implemented yet. Platform and
library choices remain subject to the spikes and acceptance gates below.

## Goal

Move everything in Flotilla that is not UI into a portable Rust core, so Flotilla
can ship on Linux (first) and Windows (later) with a Rust UI, while the macOS app
keeps its SwiftUI front end on top of the same core.

Driver: concrete demand for a non-Mac build soon. The plan therefore builds a thin
vertical slice to a Linux MVP first, and ports breadth afterwards.

## Decisions

| Topic | Decision | Why |
|---|---|---|
| Core shape | **In-process library**, not a daemon | tmux can keep sessions alive across app restarts on macOS/Linux; headless isn't a goal. A daemon adds deployment, lifecycle and protocol costs. The Linux UI links the crate directly; the Mac uses an FFI bridge, with UniFFI subject to the spike. |
| API shape | Typed commands, results, snapshots and events; serialization at boundaries | Supports both UIs. A daemon would still need authentication, transport, versioning, recovery and a client adapter. |
| First non-Mac platform | **Linux** | tmux is available, but provider behavior, paths and dependencies need Linux verification. |
| Windows | After the Linux MVP. Native ConPTY via `portable-pty`, hooks over named pipes, **sessions don't persist** across app restarts at first | No tmux on Windows; accepted trade-off. |
| Session persistence | **Keep tmux** on macOS and Linux | Existing, proven (`TmuxSessionWrapping`, `TmuxServerSupervisor`). |
| Non-Mac UI | **GPUI candidate**, pending the M0 spike; evaluate Iced or Slint if it fails | Decide on spike evidence, including distribution and licensing. |
| Terminal emulation (Rust UI) | Evaluate `alacritty_terminal` in M0 | Verify the exact pinned version, integration, transitive licenses and distribution obligations before adopting it. Do not copy GPL code into the app. |
| Swift-side models | **`SessionKit` stays** as the Swift model package; the FFI bridge maps Rust types into it | SwiftUI views and the iOS companion keep their types; Mac cutover doesn't ripple through `Features/`. |
| iPhone companion | **Stays Swift, same protocol.** `CompanionHost` stays Mac-only, fed by core events | The phone only speaks the companion wire protocol (`CompanionKit` JSON models), never the core. |

## What the iPhone companion actually depends on

- `CompanionKit` has its own wire models (`CompanionSession`, `Messages`, `DiffModels`, `SessionTranscript`, …), encoded as JSON.
- `CompanionKit` uses `SessionKit` types including `AgentKind`, `AgentEffort`, and `SessionStatus`; its transcript model also converts `TranscriptKit.CanonicalEntry`. Keep the shared Swift packages building for iOS even if the Mac switches implementations.
- The Mac host, snapshot builder, command router, transcript reader and provider adapters read state and issue commands. They need compatible operations as well as events; test pairing, commands, permissions and transcripts through the existing wire protocol.

Drift protection (M1): test the actual bridge mapping in both directions for
all enum cases and representative models, including optional fields and errors.
Separately test companion wire fixtures and host behavior; core JSON decoding
alone does not validate the host's mapping or the encrypted wire protocol.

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
| `GitKit`, plus app-layer graph, CI and commit-attribution services | `git` |
| `AgentKit` (launch plans, model catalog) | `agents` |
| `HooksKit`, plus app-layer hook configuration and event handling | `hooks` |
| `PersistenceKit` (GRDB, migrations v1–v18), `SettingsKit` | `store` |
| `ProcessKit`, `SessionProcessManager`, `TmuxSessionWrapping`, `TmuxServerSupervisor`, scrollback, metadata monitor | `runtime` |

**Stays Swift**

- All SwiftUI (`Features/`, `Components/`, `DesignSystem`)
- Platform glue: notifications, Dock badge, menu bar, keep-awake, protected-folder access, `AgentScreenshotMonitor`, speech, `ViewBridgeCrashGuard`
- `CompanionKit` and the Mac `CompanionHost`; an additional Linux host is optional in M5
- `SessionKit` as the Swift model package (Mac UI + iOS); its logic (status machine etc.) moves to Rust
- `TerminalKit` / SwiftTerm on the Mac

The table is a target ownership map, not a file-by-file inventory. `AppStore`,
feature view models, companion commands, CI polling and permission handling also
contain orchestration or domain behavior. Inventory callers and side effects per
slice before moving it; UI presentation and platform-specific behavior may remain
Swift. Windows support for each provider and hook transport is unverified.

## Boundary and lifecycle contracts

- Define one authoritative core owner per session. Commands return correlated
  success or typed errors; state changes are ordered and a snapshot plus an
  event subscription cannot miss changes. Specify startup, cancellation, shutdown,
  reconnect and bounded queues/backpressure. Terminal bytes use a separate
  ordered binary stream, not JSON state events.
- Preserve the `PTYProcessProtocol` contract needed by SwiftTerm: output fan-out,
  input, resize, exit and rebind, including initial scrollback and resize/input
  timestamps used by status detection. Specify ownership and lifetime across FFI,
  callback cancellation and main-actor delivery. Test large output, slow readers,
  Unicode/control sequences, resize, reattach and process exit without loss or
  unbounded buffering. A generic event stream alone does not provide these.
- Preserve launch-time session restoration, tmux server/socket isolation,
  worktree cleanup and error behavior. Test restart while a session is active,
  server failure, stale sockets, failed worktree creation and shutdown. tmux
  keeps processes alive across app restarts, not across server death or reboot.
- Preserve hook authentication, socket permissions, provider configuration and
  terminal permission fallback. Do not assume Unix socket integrations can be
  replaced with Windows named pipes without provider-specific verification.

## Existing data and rollout

- SQLite compatibility includes migration identifiers and their registration
  order, data encodings, indexes, constraints and transaction behavior, not just
  the final schema. GRDB registers v14 before v13; reproduce the actual history,
  not a numeric sort. Preserve WAL, busy handling and corruption recovery semantics.
  Include the separate permission log store in the inventory.
- Test fresh databases and representative historical versions, including a
  pre-v13 database and a populated v18 database generated by Swift. Check all
  persisted fields and a live WAL, then reopen after writes. Never treat an
  unsupported schema, lock or I/O failure as corruption. Define and test backup,
  recovery and downgrade behavior before the first Rust-only migration; refuse
  incompatible newer databases without modifying them.
- Mac settings are JSON in UserDefaults, not the session database. Preserve keys,
  defaults, decoding migrations, platform-specific settings and ephemeral/UI-test
  isolation; choose and test an explicit migration if their storage changes.
  Inventory other files, credentials, bookmarks and provider-owned data separately.
- Switch one complete slice at a time with one writer and explicit ownership.
  Before deleting an implementation, run parity and failure tests and document
  rollback, especially after persistent data or provider configuration changes.
  Keep a recoverable backup before irreversible migration; do not silently fall
  back to an empty store on ordinary errors.

## Layout

```
core/                       Cargo workspace
  flotilla-core/            one crate, modules: domain, transcript, git, agents, hooks, store, runtime
                            (split into crates only if compile times demand it).
                            UniFFI attributes sit behind the `ffi` feature, so the
                            Linux UI links the same crate without any FFI code.
  flotilla-rune-mvp/        Linux MVP UI (the GPUI terminal spike is retained as a reference)
  patches/                  vendored dependency fixes, see M0 progress
Packages/FlotillaCore/      Swift package: FlotillaCoreFFI.xcframework + generated
                            bindings (both `make core` outputs, gitignored) + Bridge.swift
```

Platform: the Mac core is built for **Apple Silicon only** (`aarch64-apple-darwin`);
Intel Macs are not a target.

## Milestones

### M0 — Foundation and spikes

- `core/` workspace; build an arm64 static library packaged as an xcframework, plus generated UniFFI Swift bindings, wired through `project.yml`. Generated artifacts are built locally and in CI (`make core`, a prerequisite of every xcodebuild target), never checked in.
- CI: `cargo test` on macOS and Linux.
- **Spike A — UniFFI under Swift 6:** Swift calls into Rust; Rust events land on the main actor without strict-concurrency workarounds leaking into app code.
- **Spike B — Linux UI:** render a candidate terminal grid with input, resize, scrollback and a real CLI; verify clipboard, IME, accessibility, packaging, supported display systems and dependency licenses. A scripted process provides repeatable tests; a real provider is a separate manual check.
- Establish reproducible Rust toolchain and dependency pins, macOS arm64 build and archive integration, CI caching, generated-binding ownership and license/SBOM checks. Verify Debug, Ephemeral, Release and iOS targets; iOS must not link the Mac core accidentally.

Exit: go/no-go on UniFFI and on GPUI (else pick Iced/Slint, with evidence).

Progress (2026-11-30):

- Done: `core/` workspace with the pinned toolchain (`core/rust-toolchain.toml`), `make core`, the `FlotillaCore` package wired into the Flotilla and Flotilla Ephemeral targets. Debug, Ephemeral, Release and the iOS companion build; the companion does not link the core. CI installs Rust on every macOS job, and a `core-linux` job runs `cargo test`.
- **Spike A: go.** UniFFI 0.33 generates Swift 6-clean bindings (no warnings in a clean build). `Core` has the commands-in/events-out shape: one worker thread owns the state; `CoreEventStream` turns its callbacks into an `AsyncStream` read on the main actor. Tests: the Rust status machine matches `SessionStatusMachine` on every pair, the `SessionStatus` mapping round-trips, and 2,000 events arrive on the main actor complete and in order. The app does not call the core yet, so the linker only meets Rust symbols in M1.
- Linux test machine: `Scripts/linux-dev-vm.sh` provisions an OrbStack Ubuntu 24.04 (arm64) machine with an Xfce/X11 desktop and a Sway/Wayland desktop over VNC, software Vulkan (llvmpipe), and the GPUI build dependencies.
- **Spike B: go, with caveats.** The former GPUI spike (gpui 0.2.2 + alacritty_terminal 0.26; retained under Rune's `reference/`) was exercised on X11 (Xfce) and Wayland (Sway):
  - Works: rendering (16/256/true color, bold, underline, inverse, backgrounds), wide CJK characters and color emoji on the column grid, keyboard input including Ctrl/Alt chords and application cursor mode, resize with reflow, scrollback, alternate screen (vim), paste with bracketed-paste mode, OSC 52 copy, terminal queries answered back to the PTY, and IME (ibus Pinyin over XIM: preedit at the cursor, candidate window positioned at the cursor, commit).
  - GPUI 0.2.2 needed two local dependency patches (`core/patches/`, wired via `[patch.crates-io]`): `xattr` 0.2.3 no longer compiles on Linux against current libc, and `xim-ctext` 0.3.0 rejected GB 2312 and decoded multi-charset compound text with one charset, so Chinese IME input on X11 crashed the app (zed-xim panics) or came out garbled. Both are candidates for upstream fixes; drop the patches once gpui moves on.
  - Real provider: Claude Code 2.1.332 runs in the window — the animated onboarding (block characters, true-color diff preview), arrow-key navigation with live preview, resize while running, and a clean exit on Ctrl+C with no leftover process.
  - **Gap: GPUI has no accessibility support** (no AccessKit or AT-SPI integration), so the Linux UI won't work with screen readers. **Decision (2026-11-30): accepted — screen-reader support is not essential; GPUI stays.**
  - Licenses: all 550 crates in the app's tree are permissive. The only ones to note are `option-ext` (MPL-2.0, file-level copyleft) and `self_cell` (Apache-2.0 OR GPL-2.0, used under Apache-2.0).
  - Not yet verified: IME on Wayland (needs a session with an input method, e.g. GNOME), packaging (AppImage/deb/Flatpak), and performance on real GPUs (the VM renders with llvmpipe).
- Open: CI caching of `core/target`; a license check in CI.

### M1 — Pure logic

- Port: status machine, branch naming, models, transcript codecs + tool-call pairing, diff/graph parsing, `TerminalScreenHeuristic`.
- Golden tests reuse `FlotillaUnitTests/ProviderFixtures` and the transcript fixtures: same input, same output in Swift and Rust.
- Bridge and companion contract tests (see above).
- The Mac app switches its codecs and status machine to Rust behind the existing types — the bridge is in production early.
- Retain the Swift transcript codecs needed by the iOS dependency graph until a compatible replacement exists; verify handoff and companion transcript conversion rather than assuming the Mac switch removes that dependency.

Exit: Mac ships with Rust codecs and status machine; unit tests green.

Progress (2026-11-30):

- Ported, each with a Swift-vs-Rust parity test in `Packages/FlotillaCore/Tests` (mutation-checked: deliberately broken Rust fails them):
  - Domain enums, branch naming, `/plan` parsing (`domain.rs`).
  - `TerminalScreenHeuristic` and `CursorDialog` (`hooks.rs`): all 10 provider screen fixtures plus 5,000 seeded random screens under every agent. `SessionStatusHeuristic`'s fallback was unreachable in Swift (its patterns are all permission markers, checked first) and is omitted.
  - Git output parsing, `ReviewDiff` (including the persisted fingerprint) and `GitGraphLayout` (`git.rs`): this repository's real history, edge-case diffs and 200 random commit graphs.
  - `swift_compat.rs` reproduces Swift string behavior the ports depend on. Notably, Swift's Character-based `split(separator: "\n")` does not break at `\r\n`, so CRLF lines run together in the Swift diff parser; the port keeps that until no Swift parser remains.
- **The Mac app runs on the core**: `AppStore`'s status machine decides legality in Rust (`SessionStatusMachine(legality:)`, wired in `Flotilla/App/RustCoreBridge.swift`; iOS keeps the Swift rule). Files that use SessionKit's types must not import `FlotillaCore`, whose twins (`SessionStatus`, `AgentKind`, …) would make those names ambiguous.
- macOS targets build for arm64 only (`ARCHS[sdk=macosx*]`); `make archive` and the release DMG are Apple Silicon only.
- Transcript codecs and tool-call pairing (`transcript/`): Claude, Codex, Cursor, Antigravity (SQLite via `rusqlite`; system SQLite on macOS so GRDB keeps its own, bundled elsewhere) and OpenCode's file half. Parity: 3,000 seeded random records per JSONL format, every real transcript on the machine (capped at 40 per agent), 150 random write rounds compared record by record across all five writers, and pairing. Seven injected bugs: every non-equivalent one failed the suite.
  - Image shrinking stays with the platform: the codecs take an `ImageDownsampler` foreign trait (ImageIO on the Mac; `NoImages` passes inline images through and skips path-referenced ones until Linux needs better).
  - Foundation behavior reproduced where the Swift codecs leaned on it: lenient ISO 8601 parsing (rolled-over dates, trailing junk), millisecond-truncating formatting, `Data(base64Encoded:)` padding rules in both modes, NSNumber `as? Bool`, `[[String: Any]]` all-or-nothing casts.
  - One deliberate fix: Antigravity cleanup now deletes SQLite's real `<db>-wal`/`-shm` sidecars; the Swift codec's `appendingPathExtension` produced `<db>.-wal` and never matched.
- **The Mac app's handoff and companion transcripts run on the core**: `TranscriptCodecRegistry.flotilla()` holds the Rust-backed codecs (`RustTranscriptCodecs` in `RustCoreBridge.swift`, wrappers in `Packages/FlotillaCore/Sources/FlotillaCore/TranscriptBridge.swift`), and handoff pairs tool calls in Rust. Running the CLIs (OpenCode export/import/delete, Cursor's store seed) stays in Swift until M2. TranscriptKit's Swift codecs remain for iOS and as the parity reference.

### M2 — I/O services

First slice: AgentKit, planned in [rust-core-agents.md](rust-core-agents.md) (port plus cleanup of launch, model and discovery logic).
Second slice: runner, git, worktrees and tmux control, planned in [rust-core-runtime.md](rust-core-runtime.md).
Third slice: hooks, store, settings and session orchestration, planned in [rust-core-sessions.md](rust-core-sessions.md).

- Session orchestration and restoration, git/gh runner, worktree creation, agent launch plans, hook configuration and receiver, tmux wrapper and supervisor, PTY streams, metadata and scrollback. Implement the snapshot, command and event contracts needed by both UIs.
- `store`: implement and test the migration and settings compatibility requirements above. Keep exactly one writer during transition; Rust-only migrations begin only after rollback and downgrade behavior is established.

Exit: automated Linux integration tests use an isolated tmux server and scripted provider to create, observe, restart and clean up a worktree session, including failure paths. A separate documented manual test verifies a real installed provider and its hooks.

Progress (2026-12-01):

- All three slices are done; the sessions slice (S0–S4) is recorded in [rust-core-sessions.md](rust-core-sessions.md).
- Automated exit check: `core/flotilla-core/tests/session_exit.rs` passes on macOS and the Linux VM. It covers worktree create, hook status, restart with reattach to a live pane, resume after the tmux server dies, and delete, plus missing tmux, an unwritable hook directory, a locked database and a newer-build database.
- Manual check with a real provider: Claude Code passes on macOS and the Linux VM (see `docs/providers/CHANGES.md`). M2's exit criteria are met.
- Known flake: in about one of four full `cargo test` runs on macOS, `git init` in the exit test's setup is SIGKILLed from outside Flotilla's code. Cause not found; not reproduced in the spawn path under stress.

### M3 — Linux MVP (parallel with M4)

Planned in [rust-core-linux.md](rust-core-linux.md): the UIs draw and the core decides. MVP view logic and design tokens move first (the Mac switches too), then terminal grid parity, the app, and a side-by-side gallery reviewed by eye.

- Start after the M2 contracts and runtime exist; M3 and M4 may then proceed in parallel against a versioned shared interface.
- GPUI app: sidebar (projects, sessions), create session, terminal, status badges, diff stats.
- Out of scope for MVP: Kanban, Home, CI, handoff, companion, file browser, command palette.
- Define supported distributions, architectures, tmux/git versions and installation method; verify available providers, credentials, hook support and config/transcript paths on Linux, recording versions and unsupported cases in `docs/providers/`.

Exit: a clean-machine install and dogfood covers create, terminal input/output and resize, status, diff, app restart/reattach, deletion and error recovery without touching the Mac's data.

### M4 — Mac cutover (parallel with M3)

- Start after M2's runtime and storage compatibility gates; do not run both stacks as writers of the same session or database.
- `AppStore` becomes an `@Observable` projection of core events.
- Replace `SessionProcessManager`, `HookCoordinator`, `HandoffService` and storage slice by slice. Use existing protocols where their contracts fit; adapt or revise boundaries where core ownership differs. Keep Swift platform settings storage if that is the safest compatible implementation.
- The bridge maps Rust types into `SessionKit` types; `CompanionHost` keeps working on core events.
- Remove superseded Mac implementations once their slice passes parity and rollback gates; retain any Swift implementation still needed by iOS or tests until its callers are migrated.

Exit: documented ownership inventory resolved, Mac feature and data parity verified, companion integration and targeted lifecycle/UI tests green, and release/archive builds validated on Apple Silicon.

Progress (2026-12-02):

- Done: `CoreProjectionAdapter`, `CorePilotDriver`, and `CorePTYAdapter` (`CoreTerminalStream`) own all non-demo Mac orchestration (including `UI_TESTING=1`), with `Core`-side polling, `StopSession`, `DeliverMessage`, atomic `linked_issue` creation, and `ProcessExited` pane-exit metadata.
- Handoff (`HandoffService`), `CompanionHost`, and dead-pane exit UX run on `CorePilotDriver`; unit-test host launches isolate to an in-memory store (`isUnitTestHost`).
- Retired `SessionProcessManager.swift`, `SessionMetadataMonitor.swift`, `HookCoordinator.swift` (notification dispatch extracted to `NotificationCoordinator.swift`), and `CodexAppServerStatusObserver.swift`. `SessionKit`, `TranscriptKit`, `DesignSystem`, and `CompanionKit` remain intact for `FlotillaCompanion` (iOS).
- Verified: `cargo test --locked -p flotilla-core`, `make test`, `make test-companion`, `make archive`, and `make install` pass on Apple Silicon.

### M5 — Breadth

- Linux: CI status, commit attribution, Kanban, handoff, file browser, the rest of the Mac feature set as demand dictates.
- Windows: ConPTY via `portable-pty`, hooks over named pipes, Windows provider paths, CI on Windows. Sessions don't persist across restarts.
- Optional, on demand: Rust companion host speaking the same protocol, so the phone can pair with Linux. Must be byte-compatible with the Swift side (Ed25519/X25519 handshake, ChaChaPoly channel, `FrameConnection` framing; Bonjour via `mdns-sd`), verified against test vectors generated from the Swift `CompanionKit` tests.

## Rules during the transition

- Assign one implementation as authoritative per migrated slice; changes needed by an unmigrated platform still go where its actual implementation lives.
- Use existing protocols when appropriate, with explicit adapters and parity tests; remove code only when no supported caller needs it.
- `docs/providers/` stays the source of truth for provider integration, extended with Linux (and later Windows) paths.
- Pin GPUI to a git revision; it is pre-1.0 and churns.

## Risks

| Risk | Mitigation |
|---|---|
| GPUI API churn / gaps on Linux | Pinned revision; M0 spike is a hard gate with Iced/Slint as fallback |
| UniFFI vs Swift 6 strict concurrency | M0 Spike A; keep generated code behind the bridge, never in `Features/` |
| Double maintenance while both stacks exist | Explicit ownership per slice, parity tests and removal after all supported callers migrate; M3 and M4 can proceed in parallel |
| Existing user data and downgrade | Historical migration, WAL, settings and backup/restore tests; reject unsupported versions without mutation |
| Swift/Rust model drift (incl. companion) | Bidirectional bridge tests plus companion wire and host behavior tests |
| Event loss or terminal lag across FFI | Ordered snapshot/subscription contract, bounded streams and load/reattach tests |
| Provider hooks behave differently on Linux/Windows | Per-provider verification recorded in `docs/providers/` |

## Later, not planned

- Daemon (`flotillad`) for headless/multiplayer — requires a separate transport, security and lifecycle design.
- iOS linking the Rust core directly.
