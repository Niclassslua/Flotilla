# Workstream 1: Rune terminal

## Outcome

Give a selected Rune session an interactive terminal attached to its existing tmux session. The first integration gate is scripted input and output, resize, and reattach across a Rune restart. Full terminal behavior remains required before the Linux MVP is accepted.

## Starting point and boundary

- Rune currently displays captured scrollback; it does not have a live terminal. The retired GPUI spike is preserved in `core/flotilla-rune-mvp/reference/gpui-terminal-spike.rs.txt` as a reference, not a component that can be imported.
- Agree with the session-state owner on a component boundary before implementing: the owner supplies the stable session ID, tmux connection information, and lifecycle notifications; the terminal component owns its attachment and reports errors and exit. Specify input, resize, focus, detach, and the lifetime of every attachment. Do not have the terminal create, restart, or delete sessions.
- Agree on how ordered terminal bytes, resize, and backpressure cross that boundary. Inspect the existing Rust and Swift terminal contracts before deciding whether the shared core needs a new API. Coordinate any shared-core change with the session-state owner; do not assume snapshots or `Core` events already carry a terminal stream.

## Steps

1. Inventory reusable terminal-grid, PTY, keyboard, clipboard, and IME behavior in the spike and existing terminal fixtures. Check the pinned Rune APIs and evaluate `alacritty_terminal` as the existing reference rather than assuming the GPUI renderer can move unchanged.
2. Implement attachment to the named existing tmux session, with ordered output, keyboard input, focus, resize, and error reporting. Detaching the view must not terminate the agent or replace its pane.
3. Add a scripted agent fixture that echoes input, emits ANSI and Unicode output, and records its dimensions. Prove create → attach → type → receive output → resize, including reconnect after closing and reopening Rune.
4. Complete scrollback, alternate-screen behavior, terminal queries, clipboard and bracketed paste, IME, selection, mouse reporting, hyperlinks, and accessibility. Preserve provider trust and permission prompts; never answer them automatically.
5. Reuse or establish the terminal corpus described in `docs/rust-core-linux.md`; compare terminal-grid output with SwiftTerm at recorded dimensions. Record any differences and their causes, and exercise the Linux X11 and Wayland paths that the project chooses to support.

## Acceptance

- A scripted agent remains alive across a Rune restart, receives typed input, reports the new dimensions after resize, and can be reattached without output being mistaken for a new conversation.
- Large output, Unicode/control sequences, scrolling, focus, and terminal responses work without unbounded buffering or a stalled UI. Errors are visible and do not destroy session state.
- A real installed provider is exercised separately, including startup, trust/permission prompts, interaction, resize, and reattach. Record provider version and evidence.
- Corpus comparisons and remaining platform gaps are documented; the Linux MVP terminal gate is not declared complete while required terminal behavior remains missing.

## Ownership

Own a new Rune terminal module and its focused tests. The session-state owner integrates it into `main.rs` or the eventual application-state module. Coordinate fixture names and VNC access with the test-harness owner. Do not touch the user's root `Cargo.lock` edit as part of this stream.
