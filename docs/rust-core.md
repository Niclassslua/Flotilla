# Flotilla Rust core

The macOS SwiftUI app and the Linux Rune app share the in-process library in
[`core/flotilla-core`](../core/flotilla-core). The core owns agent discovery and
launch, session orchestration and persistence, worktrees, hook processing,
status rules, and transcript codecs. Each desktop app owns presentation and
platform integration. Native Windows support is still future work.

| Client | Integration |
| --- | --- |
| macOS | [FlotillaCore](../Packages/FlotillaCore) wraps the generated UniFFI bindings. [CoreProjectionAdapter](../Packages/FlotillaCore/Sources/FlotillaCore/CoreProjectionAdapter.swift) projects core events into the SwiftUI app. The terminal uses SwiftTerm. |
| Linux | [Flotilla for Linux](../core/flotilla-rune-mvp/README.md) links the Rust library directly. Rune presents the UI and `alacritty_terminal` interprets terminal output. |
| iOS | The companion talks to the Mac app, or to the Linux app through [flotilla-companion](../core/flotilla-companion), over the [companion protocol](companion.md) and builds with the shared Swift packages. |

## Building and verifying

- Run `make core` on macOS to generate the Apple Silicon XCFramework and Swift
  bindings. The Xcode build invokes this step. The generated artifacts stay
  out of version control.
- Run `cargo test --manifest-path core/Cargo.toml --locked -p flotilla-core` for
  the core. Run `make test` for the Mac integration.
- Use the [Linux README](../core/flotilla-rune-mvp/README.md) for running and
  packaging Rune and [Linux verification](linux-verification.md) for the
  scripted, installed, and real-provider coverage.

## Runtime and data contracts

- The core serializes session commands and state changes. Clients consume
  snapshots and events, and the terminal transports PTY bytes separately from
  fleet updates. Terminal clients handle input, resize, exit, and reattachment.
- macOS and Linux use tmux to keep live agent panes running when the UI closes.
  Reopening the app reattaches to healthy panes. Recovering a conversation
  after tmux exits depends on the provider's recorded session ID and resume
  support. See [provider behavior](providers/) and [session handoff](session-handoff.md).
- The SQLite store preserves GRDB migration order and existing data encodings.
  Newer schemas are rejected. Only SQLite corruption errors trigger moving a
  database aside. See the [migration implementation](../core/flotilla-core/src/store/migrations.rs)
  and [lifecycle integration tests](../core/flotilla-core/tests/session_exit.rs).
- Session sharing (share package, redaction, share refs, `gh` comments,
  take-over) lives in `share/` and is used by both apps, so shares are
  interchangeable. See [session sharing](session-sharing.md).
- Linux uses its own profile and tmux socket. Use isolated data directories and
  sockets for local verification. On macOS, use the Ephemeral scheme for
  manual testing alongside the installed app.
