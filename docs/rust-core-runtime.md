# Runtime → Rust: process runner, git, worktrees, tmux

Next M2 slice after [AgentKit](rust-core-agents.md), from
[rust-core.md](rust-core.md). It covers what runs a session underneath: the
command runner, git operations and worktrees, and control of the tmux server
and sessions. Hooks and session orchestration get their own plan afterwards.

It ends with the part of M2's exit test this slice can reach. On the Linux VM,
an automated test creates a worktree, starts a scripted fake agent in tmux,
sees its output, restarts the tmux server, and cleans everything up.

## Ground rules

Same as the AgentKit plan, plus two that this slice needs most:

1. **Lean.** Each concept exists once. One runner, one PATH search, one
   `tmux` call helper, one `Git` type. No protocol with one implementation,
   no mock layer in Rust (tests use real git repos and an isolated tmux
   server), and no copy-pasted `Process()` setup. Size targets are listed per
   phase; a phase that grows past its target says why.
2. **Pin behavior first.** Record what the Swift code does (fixtures and the
   existing real-repo tests), then port it exactly.
3. **Fix separately.** Each fix is its own commit with its own test, recorded
   in the *Bug ledger* below.
4. **Report bugs at the end, every time.** Each phase's final report lists
   every bug found: fixed (with test), still open (with why), or not a bug
   after all. Nothing found is left only in a commit message.
5. **No lost functionality.** Every caller of a replaced Swift API is listed
   and checked off before the Swift side is removed.

## Scope

| Today (Swift) | Lines | Becomes (Rust) | Target |
|---|---|---|---|
| `ProcessKit/CommandRunning.swift` (runner, pipe draining, timeout) | 428 | `runtime/command.rs` | ~150 |
| `PATHExecutableLocator` plus Rust's `augmented_path` (two PATH searches) | ~120 | one `runtime/path.rs` | ~60 |
| `GitService` commands (excluding the parsers already ported) | ~800 | `git/commands.rs` | ~450 |
| `WorktreePlanner` and worktree create/remove | ~200 | `git/worktree.rs` | ~150 |
| `TmuxSessionWrapping` + `TmuxServerSupervisor` | 884 | `runtime/tmux.rs` | ~400 |

**Out of scope here:**
- `GhService`, CI status and commit attribution. The Linux MVP excludes CI, so they come later.
- Hooks and session orchestration (the next plan).
- The persistent store.

### Decision: the PTY stays with each UI's terminal

The core decides *what* runs: the tmux client's argv, environment and working
directory. It also controls the tmux server and its sessions. Running the PTY
belongs to the terminal widget:
- **Mac:** `SystemPTYProcess` and SwiftTerm, unchanged.
- **Linux:** the alacritty tty that the GPUI spike already uses.
- **Windows:** later, the same alacritty code uses ConPTY.

This avoids porting 418 lines of `forkpty` plus the output broadcaster, and
Windows gets its PTY free. If the companion or scrollback later need output in
the core, `tmux capture-pane` or a pipe-pane provides it without owning the PTY.

### Decision: tmux server lifetime differs by platform

- **Mac:** the server stays a non-daemon child of Flotilla and is killed on
  quit. That is a TCC workaround: daemonized, macOS can no longer attribute
  file access to Flotilla, and Documents/Desktop prompts never appear.
  Sessions come back through agent resume.
- **Linux:** there is no TCC, so the server can stay a daemon and sessions
  truly survive an app restart. That is the plan's "keep tmux" promise.

This is one setting in the tmux module, not two code paths.

## Bug ledger

Found while reading for this plan. **Confirmed** means the code plainly does
it. **Suspected** means a reproducing test comes first. Each line gets a test
name and an outcome as the phases land.

| # | Finding | Status | Where | Plan |
|---|---|---|---|---|
| B1 | A timeout kills only the direct child. `git push` (ssh), hooks or credential helpers survive as orphans. A surviving child holds the pipes, so collection waits up to the 5 s safety net and may return truncated output. This is the same bug fixed in the agents fetch runner. | Confirmed in code | `ProcessCommandRunner.terminateProcess` | Process group plus deadline-bounded reads (R1) |
| B2 | Two PATH searches: Swift's `PATHExecutableLocator` and Rust's `augmented_path`. An agent can be found by one and missed by the other. | Confirmed | ProcessKit, `agents/launch.rs` | One `path.rs` (R1) |
| B3 | When `worktree add -b` fails, the branch is force-deleted unless stderr contains English "already exists … a branch named". Git translates its messages, so with a non-English locale a *pre-existing* branch can be force-deleted. The other git parsers likewise assume English output. | Suspected (needs a localized-git repro) | `GitService.createWorktree`, runner environment | Check whether the branch existed *before* `worktree add` instead of parsing stderr, and pin git's message language for all commands (R2) |
| B4 | Production code detects the test environment through `NSClassFromString("XCTestCase")`. | Confirmed | `TmuxServerSupervisor.ensureRunning` | Injected setting; tests run a real isolated server (R3) |
| B5 | Shutdown busy-waits up to 2 s on the main actor. | Confirmed | `TmuxServerSupervisor.shutdown` | Wait off the main thread, bounded (R3/R4) |
| B6 | 19 hand-built `Process` + `waitUntilExit` calls to tmux, none with a timeout. A wedged server (for example a stale socket) can hang the caller forever, and some probes run from `@MainActor` code. | Suspected (hang); confirmed (no timeout) | `TmuxSessionWrapping` helpers | One `tmux()` helper on the R1 runner, with timeout, off the main thread (R3) |
| B7 | Worktree removal moves the directory into macOS's item-replacement directory before deleting it. That directory doesn't exist on Linux, and if the app quits mid-delete nothing sweeps the leftovers. | Confirmed (platform gap) | `GitService.moveAside` | Rename into a trash folder on the same volume, swept at launch (R2) |
| B8 | A failed `worktree add` reports exit code `-1` instead of git's real code. | Confirmed (minor) | `createWorktree` | Keep git's code (R2) |

## Phases

Each phase ends green: Rust tests on macOS and the Linux VM, the package
tests, and `make test`. It is committed and pushed to the branch.

**R0: Characterize (no behavior change).**
- Record the tmux argv as golden fixtures, the same way as the launch matrix:
  - `wrap` (new-session/attach, config, launch script) across tricky arguments and environments;
  - goal delivery (load-buffer/paste/send-keys);
  - every probe (client size, dead pane, list, kill, server check).
- The 21 `GitServiceRealRepoTests` become the spec for the Rust git module, ported test for test.
- Reproduce before fixing:
  - B1: a child that keeps the pipes open past the timeout;
  - B3: `LANG=de_DE.UTF-8` with an existing branch and a busy destination path;
  - B6: a tmux call against a deliberately wedged socket.

**R1: Runner and PATH (~210 lines).**
- `command.rs`: one synchronous `run(spec) -> Result` with arguments, cwd,
  environment overlay, stdin, timeout, process group, deadline-bounded pipe
  reads and cancellation. The agents fetch runner is the starting point. The
  Swift bridge wraps it in `async` off the main thread.
- `path.rs`: the one PATH search (macOS and Linux lists). `PATHExecutableLocator`
  and `ProcessCommandRunner` call through it.
- Fixes B1 and B2.

**R2: Git commands and worktrees (~600 lines).**
- `Git { executable, runner }` with one method per command; parsing goes to
  the existing `git.rs` parsers. The ported real-repo tests must pass.
- Worktree create and remove, keeping every safety guard:
  - never root or an ancestor;
  - never the main worktree;
  - never an unregistered directory;
  - never a locked worktree.
- Fixes B3, B7 and B8.
- Mac switch: `GitService`'s implementation calls Rust. The Swift protocol and
  `MockGitService` stay for view-model tests until M4.

**R3: tmux control (~400 lines).**
- A single `tmux(args)` helper on the R1 runner, with the socket chosen per
  process (tests and previews get their own socket).
- Config file, `wrap` argv and launch script, probes, kill/list, and goal
  delivery (paste buffer plus waiting for the pane to settle).
- Server supervisor with the per-platform lifetime setting and orphan
  detection.
- Fixes B4, B5 and B6.

**R4: Mac switch-over and removal.**
- `SessionProcessManager` uses the Rust tmux control and runner.
- Delete what is replaced: `TmuxSessionWrapping`'s process helpers,
  `ProcessCommandRunner`'s pipe machinery, the duplicate PATH search.
- The caller checklist must be fully ticked, and a manual check on the Mac must pass:
  - create a session (worktree and main checkout);
  - type into it and resize it;
  - quit and relaunch (sessions resume);
  - delete a session (worktree and branch gone);
  - remove a locked worktree (refused).

**R5: Linux integration test.**
- On the VM, against an isolated tmux socket and a scripted fake agent (a shell script that prints, waits for input and exits on request):
  - create a worktree;
  - start the session;
  - read its output through `capture-pane`;
  - send input;
  - restart the app side and reattach (daemon mode);
  - kill the server and recover;
  - delete everything and check nothing is left.
- Failure paths: missing tmux, wedged socket, worktree path taken, locked worktree.
- Runs in CI's `core-linux` job.

## Final report per phase

Each phase closes with a short report covering:
- what moved to Rust, with Swift and Rust line counts against the targets;
- tests added;
- the **bugs section**, always present: every ledger entry touched, plus anything new, marked fixed (test), open (reason) or not a bug (evidence).

## Open questions

- **Linux daemon mode:** with sessions surviving an app restart, should
  relaunching attach silently or show what kept running? Not urgent until M3.
- **Git's message language (B3):** forcing git's messages to English for every
  command also changes the stderr text shown to the user on errors. Accept
  English error text, or pin it only for commands whose output Flotilla parses?
