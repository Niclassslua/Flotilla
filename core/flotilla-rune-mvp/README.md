# Rune Linux MVP

Run from `core/` with `cargo run --locked -p flotilla-rune-mvp`. Rune stores its own sessions under `$XDG_DATA_HOME/flotilla-rune` (or `~/.local/share/flotilla-rune`) and uses the `flotilla-rune` tmux socket. `FLOTILLA_RUNE_DATA_DIR` and `FLOTILLA_RUNE_TMUX_SOCKET` can isolate a test profile. The create form currently starts Codex in an existing directory. Saving and starting tmux are reported separately.

The `reference/` directory retains the former GPUI terminal spike and its keyboard/accessibility notes for the remaining port; neither is compiled. `test-data/fleet/` preserves the old presentation fixtures. The GPUI spike used alacritty for its grid, PTY event loop, resize and key encoding; its rendering and input code are GPUI-specific. It did not implement selection, mouse reporting, hyperlinks or accessibility. The old presentation crate and root workspace have no remaining in-repository consumers; they and the pre-existing root lockfile edit are retained pending a separate decision. Removing GPUI from that workspace leaves the root lockfile stale, so root `cargo check --locked` needs a lockfile reconciliation; the independent `core/Cargo.lock` is current.

Remaining M3 work:

- [ ] Attach a Rune terminal to each session, with full output, input, IME, clipboard, escape-sequence handling and resize; port or replace the reference spike and its missing selection, mouse, hyperlink and accessibility behavior.
- [ ] Expose restart and reattach, session deletion and error recovery in Rune; verify the shared core restart and Codex Plan paths with real providers before treating those flows as accepted.
- [ ] Refresh live status, waiting reason and terminal output while Rune is open; reconcile exited agents and resume hook observation after reopening.
- [ ] Complete the Linux clean-machine and provider compatibility acceptance in `docs/rust-core-linux.md`.
