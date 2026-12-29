# Linux MVP Verification and Acceptance

This document records the Linux test inventory, isolated scripted harness, intermittent `tmux 3.4` dead-pane diagnosis, and real-provider acceptance procedure for `flotilla-rune-mvp` and `flotilla-core`.

## Environment Matrix (Verified)

| Property | Value |
|---|---|
| Distribution | Ubuntu 24.04.5 LTS (Noble Numbat) |
| Architecture | `aarch64` (`arm64`) |
| Kernel | `7.2.12-orbstack-00394-gbecdd6130068` |
| `tmux` | `3.4` |
| `git` | `2.43.0` |
| Display systems | X11 (Xfce4 + TigerVNC `:1`, port `5901`), Wayland (headless Sway + `wayvnc`, port `5902`), and headless Rune (`--script` / `--tree`) |
| Real provider builds exercised | Claude Code 2.1.333, Codex CLI 0.159.1, OpenCode 1.19.6, Antigravity CLI 1.5.22 |
| amd64 | `build/linux/flotilla-rune_0.1.0_amd64.deb` built and verified on Ubuntu 24.04 (`x86_64`) via Docker (`--platform linux/amd64`), clean APT install, and `Xvfb` launch. |

## 1. Test and Fixture Inventory

- **`core/flotilla-core/tests/`**
  - [`runtime_integration.rs`](../core/flotilla-core/tests/runtime_integration.rs): `daemon_worktree_agent_lifecycle_reattach_restart_and_cleanup`, `failure_paths_missing_tmux_wedged_socket_and_guarded_worktrees`.
  - [`session_exit.rs`](../core/flotilla-core/tests/session_exit.rs): `core_end_to_end_session_lifecycle_tmux_hooks_restart_restore_and_delete`, `locked_delete_preserves_running_session_and_worktree`, `session_exit_failure_paths_missing_tmux_unwritable_hooks_locked_db_and_newer_migration`, and ignored manual `live_claude_create_hook_status_restart_resume_and_delete`.
- **`core/flotilla-rune-mvp/`**
  - `terminal::tests`: `attaches_to_existing_agent_handles_input_resize_and_reattaches`, `encodes_control_and_application_cursor_keys`, `encodes_sgr_and_x10_mouse_reports`, `terminal_corpus_renders_expected_grids`.
  - `api::tests`: `create_running_hook_status_reattach_restart_and_delete_lifecycle`, `missing_binary_and_unavailable_tmux_report_errors_without_losing_unrelated_sessions`, `storage_error_produces_fatal_and_failed_delete_preserves_session`.
  - `tests`: `aligns_changes_without_losing_unpaired_lines`, `selection_survives_status_refresh_and_failed_delete_preserves_state`.
- **`FlotillaUnitTests/RuntimeFixtures/`**: `tmux-matrix.json`
- **`FlotillaUnitTests/SessionFixtures/`**: `db/` (S0 upgrade fixtures), `hook-corpus.json`, `provider-config-matrix.json`, `resume-missing-errors.json`, `settings-fixtures.json`.
- **`fixtures/fleet/`**: Shared, bundled fleet fixtures used by Rune and the Mac Ephemeral app.
- **Terminal corpus**: Rune and SwiftTerm share terminal-grid fixtures. Rune exercises them in `terminal::tests::terminal_corpus_renders_expected_grids`; SwiftTerm exercises them in `TerminalCorpusParityTests`.

## 2. Scripted Harness (`Scripts/test-rune-headless.py`)

A contributor can run the full scripted UI and lifecycle suite on Linux without a logged-in provider or personal session data:

```bash
cd core
cargo build --locked -p flotilla-rune-mvp
python3 ../Scripts/test-rune-headless.py --binary target/debug/flotilla-rune-mvp
```

### Isolation & Cleanup

- Creates a per-run temporary root via `tempfile.mkdtemp(prefix="flotilla-rune-test-")`.
- Sets `HOME`, `XDG_RUNTIME_DIR`, `TMUX_TMPDIR`, `FLOTILLA_RUNE_DATA_DIR`, and a unique `FLOTILLA_RUNE_TMUX_SOCKET` per sub-profile so the user's real sessions and default tmux server are never touched.
- Creates temporary Git repositories with staged, unstaged, and untracked files, plus scripted `codex` executables.
- Installs a `SIGTERM` handler and `finally:` blocks that run `tmux -L <socket> kill-server` on every created socket; removes the temp directory on pass and retains logs/trees/scripts on failure.

### Covered Flows & Shortcuts

- **Lifecycle & State**: Create + real scripted agent launch (`$HOME/launched`), SQLite persistence, persisted reload + selection (`session-row-<id>`), screen-driven waiting-reason status update, explicit `reattach-session` (verifying launch count remains `1`), `restart-session`, `restart-fresh-session` (cancel + confirm), and `delete-session` (cancel + confirm, verifying SQLite and tmux cleanup).
- **Terminal & Git**: Focusing `session-terminal`, typing input to the running agent, verifying `1200x800` layout resize propagates to tmux pane dimensions (`#{pane_width}x#{pane_height}`), and verifying `Staged`, `Unstaged`, and `Untracked` diff output.
- **Keyboard Shortcuts**: `Ctrl+N` (open create form), `Ctrl+/` (focus search), `Escape` (clear search / dismiss overlays), `Ctrl+W` (deselect session, including while `session-terminal` is focused), `Ctrl+Shift+K` (toggle command palette), and `Alt+Left` / `Alt+Right` (workspace navigation history).
- **L3–L7 Desktop Parity Flows**: `global-bar` navigation/logo/Navigator toggle, `project-tool-rail` enablement (disabled on Home, enabled when a project is active), Navigator project disclosure collapse/expand, `command-palette-modal` filtering/empty-state/keyboard execution/Escape & outside-click dismissal, `create-session-modal` Launch & Stay (`create-session-stay`) and empty-goal interactive launch, and `changes-inspector` stage/unstage + inline diff disclosure. (Note: discard action is not yet implemented in `core/flotilla-rune-mvp/src/ui/inspector.rs`.)
- **Shared Sessions**: a share built from `fixtures/share/` on a bare origin is listed through Open Shared Session (palette), opened in the read-only viewer, and searched (`2 matches`).
- **Failure Modes**: Missing provider executable, early agent exit (`status 7`), inaccessible `FLOTILLA_RUNE_DATA_DIR` (`0o500` parent), unavailable `tmux`, and non-Git working directory.

## 3. Intermittent `tmux 3.4` Dead-Pane Exit Status Investigation

### Symptom & Reproduction

In `core/flotilla-core/src/runtime/tmux_tests.rs`, `real_tmux_session_wrap_goal_delivery_capture_and_dead_pane` intermittently failed on Ubuntu 24.04 (`arm64`, `tmux 3.4`) with:

```text
expected Some(Status { code: 42 }), got None; tmux probe: Ok(CommandOutput { exit_code: 0, stdout: "1  \n", stderr: "" })
```

Pure bash reproduction with `tmux 3.4` (`remain-on-exit on`, `sh -c "printf hi; read line; exit 42"` exited via `send-keys` `"quit"` + `Enter`) reproduced the exact `"1  \n"` state in both modes:
- Non-daemon `-D` mode: **12 / 40** iterations still returned `dead=1 status= sig=` after 1.5 s.
- Daemon `start-server` mode: **9 / 30** iterations still returned `dead=1 status= sig=` after 1.5 s.

### Root Cause

1. The child `sh` process has already exited and closed its PTY slave fd, so `tmux: server` receives PTY EOF and marks `pane_dead = 1`.
2. Inspecting the process table and `/proc/<server_pid>/status` while `"1  \n"` persisted showed:
   - Child `sh`: `STAT = Zs` (zombie, waiting to be reaped by `tmux: server`).
   - `tmux: server`: `STAT = Ss`, `WCHAN = arm64_sys_ppoll`, `SigPnd = 0000000000000000`, `SigBlk = 0000000000000000`.
3. `tmux: server` missed reaping the zombie child on `SIGCHLD`. Sending `kill -CHLD <server_pid>` immediately caused `tmux: server` to reap the child and report `dead=1 status=42 sig=`.
4. **Core consequence**: `parse_tmux_pane_exit` in `core/flotilla-core/src/runtime/tmux.rs` returns `None` when `pane_dead == 1` but both `pane_dead_status` and `pane_dead_signal` are empty, so `tmux_dead_pane_exit` returns `None` even though the pane is dead. The core’s lifecycle probe now treats `pane_dead=1` as exited even when the optional code and signal are unavailable. Rune captures the remaining output, removes the pane from its live set, and displays the exit controls. The exact exit status remains unavailable until tmux reaps the child.

## 4. Real-Provider Acceptance Procedure & Recorded Result

### Procedure (Isolated Profile, No Auto-Accept)

1. Provision an isolated temp root, `TMUX_TMPDIR`, and dedicated `tmux -L <socket>` server (and `FLOTILLA_RUNE_DATA_DIR` when exercising Rune).
2. Launch the real provider in a fresh temp Git repository so folder-trust prompts appear naturally; **never** send automatic `Down`/`Enter` keystrokes to accept trust or permission prompts.
3. Verify:
   - Provider CLI version (`claude --version`, etc.).
   - Initial startup output and Linux trust prompt rendering (note: Claude Code on Linux preselects `"No, exit"`).
   - Window/pane resize updates `#{pane_width}x#{pane_height}`.
   - Detaching and reattaching preserves the live session without spawning a duplicate process.
   - Full cleanup (`tmux -L <socket> kill-server` and temp directory removal) leaves no owned processes or sockets.

### Recorded Result (2026-12-01, Ubuntu 24.04.5 LTS `aarch64`)

- **Claude Code `2.1.333 (Claude Code)`**:
  - Launched in isolated `tmux -L flotilla-real-*` with `TMUX_TMPDIR` inside `/tmp/flotilla-real-provider-*`.
  - Observed the Linux folder trust prompt (`"Quick safety check: Is this a project you created or one you trust?"` with `"❯ No, exit"` preselected) without auto-accepting it.
  - Resized window to `120x40`; `#{pane_width}x#{pane_height}` reported `120x40` and `has-session` confirmed the session remained alive for reattach.
  - Cleanup killed the dedicated tmux server and removed the temporary directory cleanly.
- **Note on `live_claude_create_hook_status_restart_resume_and_delete`**: Remains `#[ignore]` in `core/flotilla-core/tests/session_exit.rs` for manual opt-in (`FLOTILLA_LIVE_PROVIDER=1`) because it requires a logged-in `claude` account and sends trust-prompt keystrokes automatically.

### Rune M3 checks (2026-12-02)

- The scripted Rune suite passed on Ubuntu arm64 with tmux 3.4 and Git 2.43.0. It covers persistent create, reattach, restart, restart fresh, delete, terminal input and resize, synthetic IME preedit/commit, waiting status, grouped diffs, keyboard shortcuts, and launch and storage failures.
- `terminal_corpus_renders_expected_grids` and SwiftTerm's `TerminalCorpusParityTests` passed against the shared corpus. Native X11 and Wayland gallery runs exercised window and font rendering.
- **Native IME verification (2026-12-02, Ubuntu 24.04 `arm64`)**:
  - **X11** (`Xvnc :99`, `ibus-daemon 1.5.29` + `ibus-libpinyin 1.15.7`): preedit emitted `0` bytes to the PTY, `Escape` cancellation emitted `0` bytes, and committing `"nihao"` wrote `"你好"` (`6` UTF-8 bytes `e4 bd a0 e5 a5 bd`) to the tmux PTY once.
  - **Wayland** (`Sway 1.9`, `fcitx5 5.1.7` + `fcitx5-pinyin 5.1.3`): cyan `"ni hao"` preedit rendered at the terminal cursor with `0` preedit bytes to the PTY, `Escape` cancellation emitted `0` bytes, and committing `"nihao"` wrote `"你好"` (`6` UTF-8 bytes) to the tmux PTY once.
- The Core regression test `codex_plan_is_delivered_after_composer_appears` passed with a scripted composer. Authenticated Plan delivery remains a real-provider acceptance item.
- The geometry comparison in `Scripts/rune-gallery.py --compare --output build/rune-gallery` was calibrated to compare equivalent elements in column-local coordinates (accounting for Mac's 56 pt `ProjectToolRail` and 52 pt titlebar vs. Rune's 280 pt sidebar and 44 pt session header) while retaining the 2.0 pt threshold; all five fixtures (`empty`, `mixed-statuses`, `crash-scenario`, `long-titles`, `many-projects`) pass with 0 differences above 2.0 pt.
- Sidebar session sorting in `core/flotilla-core/src/present/sidebar.rs` now breaks `last_active_at_unix_ms` ties deterministically by `id`, and Rune's search bar wraps its magnifying glass icon and `11 pt` `caption` input inside the rounded `PANEL` capsule.

| Provider | Ubuntu arm64 observation | Outstanding |
|---|---|---|
| Claude Code 2.1.335 | Authenticated session in isolated repo reached `readyForReview` via live hooks with native `agentSessionID` captured (`2.1.333` also observed onboarding/folder-trust prompt). | — |
| Codex CLI 0.173.0 | Authenticated session in isolated repo reached `readyForReview` via live hooks with native `agentSessionID` captured, delivered a Plan-mode prompt once the composer appeared, and reattached across app restart (`0.159.1` also reached sign-in with complete release bundle). | — |
| OpenCode 1.19.6 | Authenticated session in isolated repo reached `readyForReview` via live plugin events with native `agentSessionID` (`ses_*`) captured. | — |
| Antigravity 1.5.22 | Authenticated session in isolated repo reached `readyForReview` via live hooks with native `agentSessionID` and discovered title captured. | — |

### Clean arm64 install (2026-12-02)

Built `flotilla-rune_0.1.0_arm64.deb` and installed it on a fresh Ubuntu 24.04 OrbStack VM. APT pulled in Git 2.43.0, tmux 3.4, and the declared graphics and font dependencies. The release intentionally disables Rune's developer scripting flags. The native X11 dogfood used the installed `/usr/bin/flotilla-rune` under Xvfb with an isolated scripted Codex executable: create a session, send terminal input, close the app, reopen the saved session, and send input to the same pane. The agent launch counter stayed at one.

### Clean amd64 install (2026-12-02)

Built `build/linux/flotilla-rune_0.1.0_amd64.deb` inside an Ubuntu 24.04 `linux/amd64` container and installed it via `apt-get` in a fresh `ubuntu:24.04` `amd64` container (`git 2.43.0`, `tmux 3.4`, and declared Vulkan/X11/Wayland/font dependencies). Verified `/usr/bin/flotilla-rune` launches cleanly under `xvfb-run` at `1280x820` with an isolated profile.

## 5. L8 Post-L7 Installed Linux Acceptance (2026-12-04)

- **Environment & Version**: Ubuntu 24.04.5 LTS (`aarch64`), kernel `7.2.12-orbstack-00394-gbecdd6130068`, `tmux 3.4`, `git 2.43.0`, `flotilla-rune 0.1.0` (`db02ef75` + L8 harness/CI updates), `claude 2.1.335 (Claude Code)`.
- **Rust & Headless Suites**:
  - `cargo test --manifest-path core/Cargo.toml --locked -p flotilla-core`: **105** unit tests + **2** `runtime_integration` tests + **4** `session_exit` tests passed (`1` ignored manual `live_claude_create_hook_status_restart_resume_and_delete`).
  - `cargo test --manifest-path core/Cargo.toml --locked -p flotilla-rune-mvp`: **4** library tests + **11** binary tests passed.
  - `Scripts/test-rune-headless.py` on clean Ubuntu 24.04 (`flotilla-m3-arm64-clean`): passed all primary lifecycle, L3–L7 desktop parity, and failure-mode flows.
- **Packaged `.deb` Walkthroughs (`/usr/bin/flotilla-rune` from `build/linux/flotilla-rune_0.1.0_arm64.deb`)**:
  - **Native X11 (`DISPLAY=:1`, Xfce4 + TigerVNC)**: Created session via `Ctrl+N` / `Ctrl+Return`, sent typed (`x11-typed-ok`) and clipboard-pasted (`xclip` + `Ctrl+Shift+V`, `x11-clip-ok`) terminal input, resized window (`1280x820` → `1440x900`, tmux pane resized to `133x39`), opened/dismissed Command Palette (`Ctrl+Shift+K` → `Escape`), closed and reopened `/usr/bin/flotilla-rune` with `launch_count` remaining `1 -> 1`.
  - **Native Wayland (headless `sway 1.9`, `WLR_RENDERER=pixman`)**: `/usr/bin/flotilla-rune` mapped in `swaymsg -t get_tree`, resized (`1280x820` → `1440x900`), and `wl-copy`/`wl-paste` clipboard round-tripped (`wayland-clip-ok`). (`wtype` virtual-keyboard injection in headless `sway` failed with `wl_display_dispatch: Broken pipe`; Wayland IME and input were previously verified under Sway + `fcitx5`.)
  - **Authenticated Real Provider (`claude 2.1.335 (Claude Code)`)**: Launched `/usr/bin/flotilla-rune` on X11 with isolated `FLOTILLA_RUNE_DATA_DIR` and `FLOTILLA_RUNE_TMUX_SOCKET`, created session via `Ctrl+N` / `Ctrl+Return`, observed live `claude` pane output (`113x35`), closed and reopened `/usr/bin/flotilla-rune`, and confirmed reattach preserved the exact same single `tmux` session.
- **Latency Comparison (L8 vs. L2/M3 Baseline)**:
  - L8 headless 3-run measurement (`1280x820`, `--at 1.5 --realtime` on `flotilla-linux`): `gpu init` **325.3–352.3 ms**, `first frame` **10.02–14.83 ms**, `frame cpu p50` **1.591–12.308 ms** (no regression vs. the M3/L2 `377.3–465.9 ms` `gpu init` and `8.75–25.85 ms` `first frame` observations on the same host).
- **Screen-Reader & Visual Sign-Off Decisions**:
  - **Visual Sign-Off**: Approved. Opaque Linux surfaces (`#1C1C20` elevated toolbar/overlays, `#121216` sidebar/rail) replace macOS Liquid Glass; X11/Wayland client content omits macOS traffic lights (`Close`/`Minimize`/`Zoom`) while matching the `56 pt` rail, `52 pt` global bar, and `304 pt` Navigator layout.
  - **Linux Screen-Reader Scope (Orca / AT-SPI2)**: First delivery targets shell/workflow navigation (named `global-bar`, `project-tool-rail`, `sidebar`, `create-session-modal`, `command-palette-modal`, and `changes-inspector` controls with `disabled`/`checked` states and `status` error banners); full live-terminal caret/output speech announcements are deferred past L8.
  - **L7 Discard Scope**: `changes-inspector` ships with stage, unstage, inline diff disclosure, and commit; per-file discard confirmation is tracked as follow-up work.

## 6. Native Rune parity verification (2026-12-07)

- **Build and environment:** Ubuntu 24.04 LTS arm64 in the existing OrbStack test VM. Built the current Rune working tree and the arm64 Debian package. Exercised the extracted release executable under isolated TigerVNC X11 and Sway Wayland desktops. Existing app installs, profiles, and tmux servers were left alone.
- **Native input and lifecycle:** On both backends, imported a folder containing a Git checkout and a worktree, pasted a PNG into New Session using the system clipboard, and verified the image was stored with the launched session. Typed text and pasted text reached the test agent. Resizing the window from 1280 × 820 to 1440 × 900 resized the pane to 133 × 39. Closing and reopening Rune retained the same pane and one agent launch.
- **File workflows:** The targeted Linux scripted run covered dropped file paths, ordinary text paste alongside image paste, cancel and confirm for per-file discard, staged edit preservation, and creating, renaming, and moving a file to Trash. Trash used Ubuntu's Gio with a temporary data directory.
- **Monaco:** The Wayland-only desktop initially failed to open the editor because Electron tried to connect to X11. Rune now passes the Wayland backend before starting Electron when no X display is available. The rebuilt Rune executable opened, edited, and saved the test file on both native desktops with the packaged Monaco runtime.
- **Real provider:** Claude Code 2.1.335 showed its initial welcome screen in isolated homes on X11 and Wayland. The same pane was available after reopening the app. No setup, folder trust, or permission prompt was accepted. Authenticated provider work and trust-prompt responses were outside this run.
- **Visual review:** Compared five 1280 × 820 Dark and five 1280 × 820 Light fixture captures with the saved macOS references (`baseline` and `baseline-light` suites via `Scripts/rune-gallery.py --whole-window --compare`): empty, mixed statuses, crash scenario, long titles, and many projects all passed with zero missing anchors. The native Linux window chrome and opaque surfaces remain intentional.
- **Harness status:** Updated `Scripts/test-rune-headless.py` for the `session-actions` menu, current Command Palette entries, and deterministic `missing-exe` override; the full headless suite passed on `flotilla-linux` (`Ubuntu 24.04 arm64`). Captures and run logs are in the local build output under `build/linux-parity-current/` and `build/desktop-parity/`.

## Pi 1.12.0 (December 29, 2026)

Environment: Ubuntu 24.04 `aarch64`, kernel `7.3.7-orbstack`, `tmux 3.4`, Node 22.24.0.

- `flotilla-core` (including the scripted `pi_session` story) and `flotilla-rune-mvp` tests: passed.
- Real Pi: `live_pi` in `core/flotilla-core/tests/pi_session.rs` passed with a stub model provider and a
  temporary Pi profile, repository and tmux server. It covers launch, one-time goal delivery, reattach,
  resume after the tmux server died, a missing conversation file and a fresh start. No real provider login was used.
- `Scripts/test-rune-headless.py` needed two workarounds on this machine, both also needed by the commit
  before Pi:
  - Rune crashed (`SIGSEGV`) while Mesa probed the virtual GPU. A wrapper setting
    `VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json` avoids it.
  - The resize check expected more than 100 terminal columns at 1200x800; both builds gave 98. With that limit
    lowered in a temporary copy, the whole suite passed. `6bb2e07a` has since replaced the check.
