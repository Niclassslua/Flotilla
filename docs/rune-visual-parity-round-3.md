# Rune Parity — Round 3

## Context

[Round 1](rune-visual-parity.md) and [Round 2](rune-visual-parity-round-2.md) closed the structural and chrome gaps, and the Round 2 follow-ups (December 8, 2026) added Git `Create PR`, Files `Open in App` and Markdown `Preview | Edit`, Rules `+ Add Template`, the `project-knowledge-table` ledger and the launcher paperclip.

This round comes from a feature-by-feature audit of `Flotilla/Features` and `Flotilla/Services` against `core/flotilla-rune-mvp`, plus paired captures taken December 8, 2026. The Mac references are `docs/plans/mac-reference/captures/` (December 4; the only later Mac UI commits, `fbabf39f` and `f44b69d6`, change fixture start-up and window minimums, not visuals) and `build/desktop-parity/` (December 7). Rune was captured fresh from `mixed-statuses` and from a scratch live project for the project tools.

Unlike Round 2, most gaps here are missing behaviour, not styling. Workstreams are ordered by user impact. Keep Linux window controls, native fonts and opaque surfaces native, and preserve existing widget keys so `Scripts/rune-gallery.py` and `Scripts/test-rune-headless.py` keep passing.

---

## Intentional Platform Exclusions

Still out of scope:
- Liquid Glass, traffic lights, Metal GPU rendering, the system accent colour (the Mac's blue segmented selections).
- The Dock waiting-count badge.
- The iPhone Companion (speech client, permission bridge, presence) and the `Permissions` / `iPhone Companion` Settings panes.
- Session naming through Apple Foundation Models (on-device, macOS 26).
- App-bundle, PDF and HEIC icon loading.
- Settings as a separate window (Rune keeps the in-window sheet).

---

## Resume here

*Status on December 8, 2026:* workstreams 1–7 are done (commits `2fe3aeda`, `69c6c80a`, `906d7215`, `114b03ae`, `565f24a0`, `7d6a9833`, `b500bcf0`); workstream 8 is done, including first-run onboarding; only the optional Linux additions are left open.

How this round works:
- One workstream at a time, one local commit on `main` each, no attribution lines. Ask before starting the next workstream.
- The user pushes and installs themselves (`! git push origin main`, `! make install`). Main is ahead of `origin/main`.
- Mark each workstream done in this file, with what changed and how it was checked.

Checks after each workstream:
- `cd core && cargo test -p flotilla-core -p flotilla-rune-mvp`.
- Gallery: `python3 Scripts/rune-gallery.py --whole-window --suite baseline --rune-bin core/target/debug/flotilla-rune-mvp --output build/desktop-parity`, then the same with `--compare` instead of `--rune-bin …` (the two flags can't be combined). Repeat for `baseline-light`. Exit code 0 means no difference.
- Headless on Linux: `orb -m flotilla-linux bash -lc "cd $PWD/core && CARGO_TARGET_DIR=\$HOME/flotilla-rune-target cargo build -q -p flotilla-rune-mvp && cd .. && python3 Scripts/test-rune-headless.py --binary \$HOME/flotilla-rune-target/debug/flotilla-rune-mvp"`.
- Screenshots: `core/target/debug/flotilla-rune-mvp --script steps.json --size 1280x820 --scale 1 --at N --realtime --settle --snap out.png --tree out.json`. A step is `{"t": 0.5, "key": "<element key>", "type": "tap", "wait_s": 5}` (or `"type": "key", "name": "k", "cmd": true`). Isolate with `FLOTILLA_RUNE_DATA_DIR`, `TMUX_TMPDIR` and `FLOTILLA_RUNE_TMUX_SOCKET`, and kill that tmux server afterwards. Fixture mode (`--fixture mixed-statuses`) disables the launcher and Review, so project tools need a live data dir with a real git project. Set `FLOTILLA_RUNE_SIMULATE_MISSING_TOOLS=none` to hide the tool banner.

## Workstreams

### 1. Quick fixes
*References:* [Rune session.rs](../core/flotilla-rune-mvp/src/ui/session.rs) · [Mac DetailColumn.swift](../Flotilla/Features/Shell/DetailColumn.swift) · [Mac SessionBar.swift](../Flotilla/Features/Session/SessionBar.swift)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Crashed recovery copy | "The Codex CLI process exited unexpectedly. Review its configuration or restart the session." (`DetailColumn.swift:410`) | Crashed and not-running both say "No … process is attached. Check Settings or restart the session." (`session.rs:342`) | Split the message by state; use the Mac wording for both, including "Check its executable in Settings, then restart the session." |
| Recovery sizing | 56 pt badge, 15 pt message, regular-size capsule buttons | Smaller badge, caption-size message, small buttons | Match badge, message and button sizes. |
| Session bar metadata | Branch name and checkout path as mono text; elapsed `8d 8h 22m` | `session-branch` / `session-worktree` are icon-only; elapsed `8d 9h` | Show branch and path text (truncating middle) and the minutes in elapsed time. |
| Home date | Locale-formatted ("Monday, 7. December") | Fixed English ("Tuesday, December 8") | Format through the user's locale (`LC_TIME`). |
| Home buttons | `Import Workspace` beside `Add Project` in the Projects header, filled secondary style | Header shows only `Add Project`; empty-state `Import Workspace` has no fill | Add the header button and the filled secondary style. |
| Settings footer & path | Version (`Flotilla 0.1.0 (2)`); base directory shown as text with `Choose…` | "Flotilla · Beta"; base directory is an editable text field | Show the package version; show the path as text, keep editing through `Choose…`. |

*Done December 8, 2026:* all six rows. The Focus bar now budgets branch and worktree text from its measured width, so the title and project keep priority as on the Mac. The Home date order follows `LC_ALL` / `LC_TIME` / `LANG` (names were already localised by `date`). Settings shows the crate version; Rune has no build number to match the Mac's `(2)`.

### 2. Keyboard shortcuts
*References:* [Mac WorkspaceMenuCommands.swift](../Flotilla/App/WorkspaceMenuCommands.swift) · [Rune main.rs `handle_global_key`](../core/flotilla-rune-mvp/src/main.rs)

Rune has `⌘/Ctrl` N, K, ⇧R, ⇧G, S, W, / and F, plus Alt ←/→ for history. Add the rest of the Mac menu, using `primary()` (Ctrl on Linux):

| Command | Mac shortcut |
| --- | --- |
| Home / All Sessions | ⌘1 / ⌘2 |
| Focus / Grid / Board layout | ⌃⌘1 / ⌃⌘2 (exists) / ⌃⌘3 |
| Issues / Files / Skills / Rules | ⇧⌘U / ⇧⌘F / ⇧⌘K / ⇧⌘I (Git ⇧⌘G exists) |
| Previous / Next Session | ⌥⌘[ / ⌥⌘] |
| Back / Forward | ⌘[ / ⌘] (keep Alt ←/→ too) |
| Restart Session | ⌘R |
| Delete Session… | ⌘⌫ |

Check for clashes with terminal input before claiming a Ctrl chord on Linux. Each new binding is a behavioural contract, so give it a unit test like `cmd_k`/`ctrl_shift_k` in `main.rs`.

*Done December 8, 2026:* the whole table, as a `Keybind` map in `main.rs` (`shortcut`, `run_shortcut`), with unit tests on both platforms. Off macOS:
- ⌃⌘ becomes Ctrl+Shift (Focus Ctrl+Shift+1, Board Ctrl+Shift+3).
- Skills is Ctrl+Shift+S, because Ctrl+Shift+K is the palette.
- Previous/Next Session is Ctrl+PageUp/PageDown, because AltGr types brackets on many layouts.
- New Session also takes Ctrl+Shift+N.

**Behaviour change:** while a session or grid terminal has focus, plain Ctrl+letter now goes to the shell (Ctrl+W, Ctrl+R, Ctrl+[ …) instead of the app (`terminal_owns`). Ctrl+digit and Ctrl+, still reach the app, and every app chord answers with Shift added. `Scripts/test-rune-headless.py` now checks both halves (Ctrl+W stays in the terminal; Ctrl+Shift+W goes Home). GNOME's IBus may claim Ctrl+Shift+U (Issues) for Unicode entry.

### 3. Startup tool check
*References:* [Mac StartupWarningBanner.swift](../Flotilla/Features/Settings/StartupWarningBanner.swift) · [StartupCheckViewModel.swift](../Flotilla/Features/Settings/StartupCheckViewModel.swift) · [Rune shell.rs `banners`](../core/flotilla-rune-mvp/src/ui/shell.rs)

- [x] Probe `git`, `gh` and `tmux` at launch (`ui/tools.rs`, core `locate_executable_in`). Missing Claude Code and Codex CLI come from the service's existing agent scan. Like the Mac before agents are chosen, other agents are never flagged.
- [x] Show the Mac's dismissible "Some command-line tools are unavailable" banner at the top of `banner-stack`, listing the missing names (as the Mac does; it doesn't describe what each one costs). Hidden in fixtures.
- [x] Add Supporting Tools (path or "Not found", plus `Rescan Tools`) to Settings › Agents, where the Mac has it.

*Done December 8, 2026.* The scan is three PATH lookups, so it runs on the UI thread. `FLOTILLA_RUNE_SIMULATE_MISSING_TOOLS=gh,tmux` (or `none`) pins the result, like the Mac's `UI_TESTING_SIMULATE_MISSING_TOOLS`. The headless suite pins `none` and checks that the banner shows and dismisses.

### 4. Launcher model catalog
*References:* [Mac ModelCatalogCache.swift](../Flotilla/Services/ModelCatalogCache.swift) · [core agents/fetch.rs](../core/flotilla-core/src/agents/fetch.rs) · [Rune create.rs](../core/flotilla-rune-mvp/src/ui/create.rs)

- [x] Replace `descriptor.fallback_models` with `fetch_model_profiles` / `fetch_model_families` (`ui/models.rs`). The fetch runs off the UI thread when the launcher opens, once per agent and OpenCode plan, cached for the session, with a 6 s timeout like the Mac. The static list shows while loading and when the CLI is missing or fails. Fixtures never fetch.
- [x] Drive the Effort picker from the selected model's profile (`effort_options`, clamped when the model changes). For Antigravity and Cursor Agent, the Model picker lists families, Effort lists that family's variants and rewrites the slug, and the command preview drops `--effort`.
- [x] Add the `OpenCode Plan` setting (None / Zen / Go) to Settings › Agents when OpenCode is selected, as on the Mac.

*Done December 8, 2026.* Checked live on the Mac: all five CLIs answer in 0.5–3 s. The headless suite's stub agent now ignores `codex debug models`, so the catalog probe doesn't count as a launch.

### 5. Commit attribution
*References:* [Mac CommitAttributionService.swift](../Flotilla/Services/CommitAttributionService.swift) · [CommitAttribution.swift](../Flotilla/Features/Projects/CommitAttribution.swift) · core `settings.rs`, `store/`

Rune only reads `flotilla-agent` trailers (`home.rs:803`). Agents launched from Rune leave no attribution.

- [x] Port the hooks, payload, ingest and lookup to core (`flotilla-core/src/git/attribution.rs`). The files on disk match the Mac format, and the hook scripts are copied word for word. Core's agent launch now sets the hooks environment, and changing settings rewrites running sessions' payloads. Rune's own commit buttons (session Changes, Project Git) attribute to the session.
- [x] All three modes, with end-to-end core tests against real git: Local records commits and follows an amend, Shared commits the marker and prompt, Off records nothing. The headless suite checks that a commit made by an agent Rune launched gets recorded.
- [x] Settings › Git › Commit History: mode, the Mac's explanations, `Delete Records…` with confirmation. The per-project override is a row per project in the same section, because Rune's native context menus don't exist on Linux.
- [x] Home charts count attributed commits by agent. The Project Git `BY` column comes with workstream 6.

*Done December 8, 2026.* **Mac effect:** since core took over launching, the Mac app no longer gave agents the attribution environment; only its own commit buttons recorded attribution. Core's launch now sets it, and the Mac gives core the same support folder its attribution service reads (`TmuxSessionWrapping.defaultSupportDirectory()`). So agents launched from the Mac record attribution again with no Swift change. That has not been checked in the Mac app yet. Ingestion happens on lookup instead of on a 2 s timer.

### 6. Project Git
*References:* [Mac ProjectGraphView.swift](../Flotilla/Features/Projects/ProjectGraphView.swift) · [CommitDetailView.swift](../Flotilla/Features/Diff/CommitDetailView.swift) · [DiffPanelView.swift](../Flotilla/Features/Diff/DiffPanelView.swift) · [Rune project_git.rs](../core/flotilla-rune-mvp/src/ui/project_git.rs)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Commits table | Columns COMMIT / CHANGES / BY / WHEN / ID, day group headers with counts, lane circles | Two-line cards with SHA, message and refs | Rebuild as a column table with day groups. |
| Branch filter | `All branches` plus per-branch chips, commit search, refresh icon | Filter field only | Add branch chips and the search/refresh row. |
| Legend footer | Branch tip / Merge / Root legend and "2 commits · 1 lane · 2 branches" | None | Add the footer. |
| Unseen commits | Highlights commits since the last visit; Settings › Git toggle | None | Track a per-project last-seen SHA, mark newer rows, advance on leaving; add the toggle. |
| Commit detail | Author avatar, authored date, branch chip, parent, `Explain with Agent`, `Generate Changelog`, "1 file changed" bar, expandable per-file diffs | SHA, title, author, file list with hunk counts, `Copy SHA` | Add the header, both agent actions and expandable diffs. |
| Changes header | "1 changed file +1", section header with count and `Stage All`, `M`/`A` status badges, stage/discard icons, "Stage files to commit" caption; icon+label Push / Create PR / refresh | Text buttons, no summary line | Add the summary, section header and icon buttons. |
| Tabs | Changes / Commits fill the width in equal halves | Compact left-aligned tabs | Stretch the tabs. |

*Done December 8, 2026:* all seven rows, rebuilt in `ui/project_git.rs` from the Mac's `ProjectGraphView`, `ProjectGraphRendering`, `CommitDetailView` and `DiffPanelView`.
- **Commits:** a COMMIT / CHANGES / BY / WHEN / ID table with sticky day headers and counts, 34 pt rows, the Mac's lane palette and dot shapes (tip ring, hollow merge, root ring), and dimming of the other lanes while one is selected. Rows show the NEW, unpushed and ref chips, the author mark plus the agent logo, and a web link when the remote is GitHub-style. ↑/↓ moves the selection. The branch chips filter to commits reachable from that branch tip. Search covers subject, author, email, SHA prefix and body. The empty states and the legend footer match the Mac.
- **Unseen:** the last-seen tip is stored per scope in `git-last-seen.json` in the support directory and read once per visit. It advances when you leave Commits (another page, the Changes tab, another scope) or click the `N new` chip. The first visit marks nothing. "Highlight commits you haven't seen" is now first in Settings › Git › Commit History.
- **Detail:** subject, body, SHA chip with copy, Open on the Web and "not pushed". Then author mark, authored date, attribution line, the session prompt, ref chips and parent buttons that jump. `Explain with Agent` and `Draft Notes with Agent…` open the launcher with the Mac's prompts. `Copy Markdown Snippet` copies the Mac's release note. Below that: the file count, stat chips, the proportion bar, and expandable per-file hunks.
- **Changes:** summary, total stat, Push / Create PR / refresh icon buttons; collapsible Staged / Changes / Untracked sections with `Stage All` / `Unstage All`; kind badges; stage, unstage and discard icons (discard asks first); the "Stage files to commit" hint; Enter commits.
- **Tabs:** Changes and Commits split the width equally.

Simplifications: attribution comes from the `flotilla-agent` trailer and Flotilla's records, without the Mac's author-identity and session-branch guesses. Long bodies show in full (no Show more). Changes doesn't poll every 1.5 s, and discard is offered only on unstaged and untracked rows. Dates read "8 Dec 2026 at 10:49" in local time, not locale-formatted. Checked with the core and Rune tests (new: branch filter, unseen marker, web URLs, dates), both gallery baselines and the Linux headless suite. Also checked live against a scratch repository with a merged branch and staged, unstaged and untracked files: branch filter, file expansion, unseen chip and "Seen before" divider after leaving and committing, and Explain opening the launcher.

### 7. Project Overview and Skills/Rules detail
*References:* [Mac ProjectOverviewViewModel.swift](../Flotilla/Features/Projects/Workspaces/ProjectOverviewViewModel.swift) · [LedgerDesign.swift](../Flotilla/Features/Projects/Knowledge/LedgerDesign.swift) · [KnowledgeDetailView.swift](../Flotilla/Features/Projects/Knowledge/KnowledgeDetailView.swift)

| Area | Mac Reference | Current Rune Gap | Target Change |
| --- | --- | --- | --- |
| Overview masthead | "+1 −0 · 1 file · 1 commit/wk" | "0 sessions/wk 2 commits/wk" | Show working-tree churn and file count. |
| Overview context | Working-tree diff bar, worktree `1 active` badge, This Week table (Commits, Sessions, Churn with bar) | Plain text lines | Add the bar, badge and table. |
| Overview feed | Session hero card with diff badge, status and agent | Commit rows only in this capture | Verify the hero card with a live session. |
| Ledger rows | 22 pt agent icon tile; subtitle is the item description; brand-coloured framework label; `empty` / `20 bytes` sizes; global titles `~/.claude/CLAUDE.md`; orange leading edge on selection | No tile, path as subtitle, orange framework label, `0 B` / `298 B`, bare file names | Match all six. |
| Detail header | Large agent icon, mono path title, `global` chip, description, size and date meta, open-externally and `Edit` | File name and `Edit` | Rebuild the header. |
| Files tree icons | Agent logos for `.claude` / `CLAUDE.md`, `M↓` for Markdown | Coloured dots; row `…` buttons always visible | Use file-type icons; show `…` on hover or selection. |

*Done December 8, 2026:* all six rows.
- **Overview** (`ui/project_overview.rs`): the masthead instrument row is the Mac's (branch · ↑unpushed · `+N −N` or `clean` · files · commits/wk), each segment a link into Project Git. The context column has the Mac's working-tree block (branch, ↑ chip, `DiffBar`, counts), a worktrees header with an `N active` chip and `WorktreeContextRow`s (home/status/hollow indicator, metrics, subtitle), and the This Week chart with the Commits / Sessions / Churn table and churn bar. Feed nodes are status-coloured (ringed on the hero, hollow for commits); the hero card is status-tinted with branch, diff, badge and agent. Checked with the `mixed-statuses` fixture, whose sessions are live.
- **Skills/Rules** (`ui/project_knowledge.rs`, core `project/knowledge.rs`): items carry a description (skill frontmatter `name`/`description`, including `>-` block scalars; the Mac `ruleSubtitle` for rules). Rule titles are relative paths, global ones `~/…`. Rows have the 22 pt `KnowledgeIconTile`, the brand-coloured framework (skills only, as on the Mac), Mac byte sizes (`empty`, `20 bytes`, `7 KB`) and a tinted leading edge on selection; the groups have count headers. The detail header has the 44 pt tile, title, framework and scope chips, description, size and age, open-externally and Edit. The reader hides frontmatter. The Mac also lists `SKILL.md` files among project rules, so Rune keeps doing so.
- **Files** (`ui/project_files.rs`): `file_glyph` gives agent logos (by name, e.g. `.claude`, `CLAUDE.md`), `M↓` for Markdown and a tinted file or folder; directories get chevrons. The row `⋯` shows only on hover or selection.
- Checked: tests, both gallery suites (no difference), the Linux headless suite, and live captures of Overview, Skills, Rules and Files in the scratch project.

### 8. Smaller gaps

- [x] **Settings:** `Show CI before a session's first commit` (already honoured in `inspector_checks.rs`, but only editable in the settings file) (`Highlight commits you haven't seen` was added with workstream 6). *Done:* a GitHub Checks section in Settings › Git, with the Mac's label and note. The inspector now reads the live setting on every poll, so switching it applies to sessions already open; the start-up copy on `SessionService` is gone.
- [x] **Screenshot preview:** zoom in/out, 100 % and fit, like `ZoomableImageView`. *Done:* zoom out / percentage / zoom in / Fit / 100% in the preview header, ⌘+ ⌘− ⌘0 ⌘9, ×1.25 steps within the Mac's bounds (half the smaller of fit and actual, up to 8× the larger), and the zoomed image scrolls both ways. Unit-tested math; not checked live, since that needs an agent transcript with images.
- [x] **Markdown:** inline emphasis, clickable links and tables in `ui/markdown.rs` (needs rich text spans in Rune). *Done:* Rune's `rich` text now carries italic, inline code, links (http(s) open in the browser) and tables. **Bold is not visible yet:** Rune applies span size and italic but not span weight on the variable Inter face, so bold spans render regular until Rune fixes that. Strikethrough renders plain (Rune spans have no strike).
- [x] **Issues layout:** the Mac puts full-width search above a centred filter and shows load errors across the whole pane, not inside the list column. *Done:* as the Mac's `HSplitView`, the detail pane exists only for a selected issue, so search, the centred filter and a load error span the whole pane.
- [x] **Grid toolbar:** the Mac uses icons for dim (eye), add-all and clear; Rune uses a `Dim` text button. *Done:* Lucide `eye`, `copy-plus` and `copy-slash` (added to `assets/lucide`).
- [x] **First-run onboarding:** the full Mac welcome sheet, ported view for view with the Mac's sizes and colours (`ui/onboarding.rs`, `ui/onboarding/tour.rs`, rules in core `onboarding.rs`). All four pages: the auto-playing tour with all five chapters (the iPhone scene included), the agent picker, Under the Hood and the setup list.
  - Intended differences: the miniature window has Linux controls on the right, the iPhone row's **Pair…** is disabled ("iPhone Companion isn't available on Linux yet"), and install commands follow `/etc/os-release` (apt, dnf, pacman, zypper, else the install page).
  - Approximations: SF Symbols are Lucide glyphs, the blurred glow is a radial ramp (Rune caps blur), an unselected agent logo is greyed by a tinted copy (Rune has no saturation filter), and Reduce Motion still waits the 1.6 s launch delay.
  - Shows when `onboardingVersion < 1`, never for a profile with projects or sessions, and never under the headless suite unless `FLOTILLA_RUNE_SHOW_ONBOARDING=1`. Skip or Esc sets the version. Launch also saves the agent choice and the notification setting, imports the project picked in the native folder dialog (xdg portal; a typed path when no dialog can open), and opens the launcher in it. Reopen from the palette or Settings ▸ General ▸ Welcome.
  - The agent choice now filters the launcher's agents, Settings' default-agent options and the missing-tools banner, as on the Mac. Enabling Rune's `native-file-dialog` feature also makes Settings' worktree **Choose…** work (it errored before).
  - `FLOTILLA_RUNE_ONBOARDING_STATE=p0c2t2` (page, chapter, tick, `l` for launching) pins a frame for captures.
  - Checked: core and Rune unit tests (version gate, enabled agents, install commands, tour state per tick, subtitle wording, keep-one-agent), both gallery baselines (no difference), the Linux headless suite with a new onboarding flow (Skip remembered across launches, then pick an agent, choose a repo via the scripted folder dialog, Launch → launcher open, settings and project saved), and Rune captures of every page in dark and light. Not done: the pixel compare against Mac captures, which needs a Mac capture test run through the Flotilla test host.
- [ ] **Optional Linux additions:** a tray icon with the waiting count (Mac menu-bar extra) and a "relaunch to update" banner when the installed package changes while running.

*Checked December 8, 2026:* tests, both gallery suites (no difference), the Linux headless suite, and live captures of the Issues error state, the grid toolbar and a Markdown file with emphasis, code, a link and a table.

---

## Verification

- `cargo test -p flotilla-core -p flotilla-rune-mvp`, with new tests for each shortcut, the tool probe, model-catalog fallback and attribution environment.
- `Scripts/rune-gallery.py --whole-window --compare` for `baseline` and `baseline-light`.
- `Scripts/test-rune-headless.py --binary …` on `flotilla-linux`.
- Paired captures against `docs/plans/mac-reference/captures/`. Rune lacks the Mac's `parity-git` fixture and disables the launcher and Review in fixture mode, so project tools, launcher and Review need a live scratch project. Porting `parity-git` to Rune would make these repeatable.
