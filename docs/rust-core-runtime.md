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
| B1 | Timed-out commands left descendant processes and pipes open. | Fixed | R1 | `timeout_kills_entire_process_group_leaving_no_orphan_b1` |
| B2 | Swift and Rust searched different PATHs. | Fixed | R1 | `augmented_path_preserves_order_and_deduplicates` and `locate_executable_finds_additional_and_user_local_and_rejects_non_exec` |
| B3 | Failed worktree creation could delete a pre-existing or concurrently created branch. | Fixed | R2 | `create_worktree_localized_git_does_not_delete_preexisting_branch_b3` and `failed_worktree_add_preserves_branch_created_concurrently` |
| B4 | Production detected XCTest to choose a socket and suppress startup errors. | Fixed | R3/R4 | Xcode's test action provides `FLOTILLA_TMUX_TEST_MODE`. `TmuxServerSupervisorTests` exercises the real socket and owned child. |
| B5 | Owned tmux shutdown waited on the main actor and could be skipped before window appearance. | Fixed | R3/R4 | `testEnsureRunningStartsNonDaemonChild` and the isolated Ephemeral quit check below |
| B6 | Unbounded tmux calls and synchronous lifecycle probes could freeze the UI. | Fixed | R3/R4 | `probes_time_out_on_wedged_socket_b6`, `testStoppingDuringStalledTmuxProbePreventsLatePTYStart` and the concurrent restart and handoff regressions |
| B7 | The Swift item-replacement API did not work on Linux, and interrupted removals left trash. | Fixed with a design change | R2 | Git owns removal and its lock checks. The sweeper recognizes marked trash written by the earlier Rust implementation. `remove_worktree_safety_guards_dirty_stale_and_trash_sweep_b7`. |
| B8 | Worktree add discarded Git's exit code. | Fixed | R2 | `failed_worktree_add_keeps_git_exit_code_with_existing_empty_destination_b8` distinguishes Git's exit 73 from preflight. |
| B9 | Rust spawned children, including the owned tmux server, with the calling GCD thread's blocked signal mask. That server never reaped dead panes, so the exit banner never appeared, and it ignored SIGTERM at shutdown, which leaked test servers. | Fixed | R4 | `child_does_not_inherit_a_blocked_signal_mask` and `testAgentExitInsideTmuxIsConfirmedWithItsExitCodeAndClearedByRestart`. Both spawn paths clear the mask before exec. |
| B10 | Global tmux options were applied in a detached task, racing the first pane on a warm server. | Fixed | R4 | Server preparation awaits the options before any PTY starts. The real Rust dead-pane test applies them the same way. |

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

## Closeout

| Phase | Swift replaced | Rust production lines | Coverage and findings |
|---|---:|---:|---|
| R0 | 0 | 0 | Recorded argv, config, goal commands, and probes in the tmux matrix. `RuntimeCharacterizationTests.testTmuxMatrixFixtures` runs the Rust implementation through the Swift bridge. The Rust fixture test checks launch and config parity directly. The real Git and wedged-socket tests exercise B1, B3, and B6. |
| R1 | ~548 | 405 / ~210 | B1 and B2. Separate pipe readers, EOF handling, cancel wakeups, stdin support, and provider PATH augmentation account for the difference. Cancellation now wakes the same condition variable under its predicate lock. The runner owns process-group termination. |
| R2 | ~1,000 | 918 / ~600 | B3, B7, and B8. The bridge keeps typed Git output and errors, and Git owns removal and lock enforcement. Rust tests group lifecycle, guard, and command coverage. The retained Swift real-repo suite runs pagination, merge parent, per-file diff, branch decoration, and push/fetch cases against the same Rust implementation. |
| R3 | ~884 | ~760 / ~400 | B4, B5, and B6. Includes launch script quoting, stable goal delivery with cancellation, bounded subprocesses, and process ownership checks for TCC. Tests cover a wedged socket, simultaneous supervisor starts, and orphan daemon reuse. |
| R4 | App callers and Swift process helpers | Uses R1–R3 | Startup restoration, explicit restart, handoff and rollback, delete, resize recovery, and quit all use async tmux control. A pending launch checks that its session still owns the attempt after each probe. Restart and handoff wait for the outgoing PTY and tmux pane before launching. B9 and B10. Isolated Ephemeral check covered creation (worktree and main), input, resize, quit, restore, and delete. |
| R5 | 0 | 0 | The Linux CI job installs tmux and exercises actual PTY attachment, input, independent app-side reattachment, dead-pane status, server recovery, and worktree, branch, and server cleanup. Failure cases cover missing tmux, a blocked probe, cancellation, occupied paths, and locked worktrees. |

### Caller checklist

- [x] ProcessKit command runner and executable locator feed AgentKit, GitKit, startup checks, and existing Swift command callers through Rust.
- [x] GitService retains its protocol for projects, workspaces, diff/review, sessions, and companion routing. Git parsers preserve the existing Swift-facing result types.
- [x] SessionProcessManager and SessionProcessStarting cover creation, launch recovery, restart, delete, handoff, rollback, automatic resume retry, client refresh, and resize recovery.
- [x] Desktop menu, sidebar, detail, grid, Kanban, and launcher shortcuts await restart through tasks. The companion command router awaits the same store operations before acknowledging them.
- [x] Workspace startup and the termination delegate handle supervisor boot, orphan reaping, and owned-child shutdown. Screen capture and the tmux client, pane, and goal probes share the socket configuration.
- [x] Real-pipeline, supervisor, handoff, resize, app lifecycle, UI and characterization tests use the updated call sites.

### Decisions and open verification

- A failed `worktree add` can leave a branch if Git created it before failing. An earlier absence check cannot establish ownership in a concurrent repository. Flotilla reports the retained branch and never deletes it as error recovery.
- Git performs registered worktree removal directly. The raw filesystem rename could race an external lock or path replacement. Direct removal can take longer on large trees and stays off the main actor. Only previously marked Flotilla trash is swept. Unmarked legacy trash remains.
- Git errors use the pinned locale throughout this slice. Windows remains outside the verification matrix.
- The observed Linux dead-pane failure came from the real test starting its pane without applying Flotilla's global options, so `remain-on-exit` stayed off. The test now applies them the way the app does. B9 was a separate cause of missing dead-pane banners on the Mac.

## Open questions

- **Linux daemon mode:** with sessions surviving an app restart, should
  relaunching attach silently or show what kept running? Not urgent until M3.
- **Git's message language (B3):** forcing git's messages to English for every
  command also changes the stderr text shown to the user on errors. Accept
  English error text, or pin it only for commands whose output Flotilla parses?
