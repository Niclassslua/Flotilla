# Sessions → Rust: hooks, store, orchestration

Third and last M2 slice, after [AgentKit](rust-core-agents.md) and the
[runtime](rust-core-runtime.md), from [rust-core.md](rust-core.md). It moves
what decides a session's life: hook wiring and events, the database and
settings, and the orchestration that starts, restores, observes and deletes
sessions. When it lands, the core can run a session end to end without Swift.

It ends with M2's exit test. On the Linux VM, an automated test drives the
core's command/event interface. It creates a worktree session with a scripted
provider that writes hook events, sees status change from those events,
restarts the tmux server, restores the session, and deletes it. Failure paths
are covered too. A documented manual test does the same with a real installed
provider.

## Ground rules

Same as the runtime plan:

1. **Lean.** Each concept exists once. One event parser per line, one tailer,
   one store, one status funnel. No protocol with one implementation and no
   Rust mock layer: tests use real files, real SQLite and an isolated tmux
   server. Each phase has a size target and says why if it grows past it.
2. **Pin behavior first.** Record what Swift does (fixtures and the existing
   tests), then port it. Where Swift is wrong, the fixture records the
   correct behavior and the ledger says why.
3. **Fix separately.** Each fix is its own commit with its own test, recorded
   in the *Bug ledger* below.
4. **Report bugs at the end, every time.** Each phase's report lists every
   bug found: fixed (test), open (reason) or not a bug (evidence).
5. **No lost functionality.** Every caller of a replaced Swift API is listed
   and checked off before the Swift side is removed.

## Scope

| Today (Swift) | Lines | Becomes (Rust) | Target |
|---|---:|---|---:|
| `HookEventReceiver` (tailing, per-provider parsing, permission and identity events) | 716 | `hooks/events.rs` | ~300 |
| `HookConfigurationWriter` (Claude/Codex launch args, Antigravity/Cursor/OpenCode files, wrapper scripts) | 887 | `hooks/config.rs` | ~450 |
| `SessionStatusObservation` (arbiter), `WaitingNotificationGate`, `SessionScreenMonitor` | 279 | `session/status.rs` | ~150 |
| `TerminalScreenHeuristic`, `CursorDialog` (Swift copies; Rust versions exist) | 414 | deleted | 0 |
| `GRDBSessionRepository`, `Records`, `PermissionLogStore`, `MutationBlockedSessionRepository` | 1,555 | `store/` (rusqlite) | ~750 |
| `AppSettings` and its stores | 897 | `settings.rs` (serde) | ~300 |
| `HookCoordinator`, `SessionMetadataMonitor`, `SessionScrollbackStore` | 582 | `session/` | ~350 |
| Session lifecycle in `AppStore` (create, restore, restart, delete, handoff probation) and the remaining `SessionProcessManager` decisions | ~1,300 | `session/lifecycle.rs` | ~600 |

About 6,600 Swift lines become about 2,900 Rust lines. The large cuts come
from parsing each hook line once into one enum instead of three passes over
`[String: Any]`, serde derives in place of hand-written `Codable` and GRDB
records, and dropping byte streaming for scrollback (see the decision below).

**Out of scope here:**
- `AppStore` becoming an observable projection of core events. That is M4.
  This slice builds the orchestrator and switches the Mac's leaf services.
- Handoff transcript conversion (already in Rust) and CLI-side handoff steps.
- CI status, commit attribution capture, `GhService` and the companion host.
  Their *tables* move with the store because the store has one writer.
- Platform glue: notifications, Dock badge, screenshots, speech.

### Decision: the core starts tailing where launch left the file

Today every launch, including a reattach to a still-running agent, truncates
the hook event file and deletes the companion's queued prompts (B11). The core
knows which case it is in, so:
- **Fresh launch:** truncate, then tail from offset 0. The tailer is armed
  before the process starts, so early events like `SessionStart` are not
  missed.
- **Reattach to a live pane:** leave the file and side files alone and tail
  from the current end. Status catches up from the screen and the next hook.

One parse per line produces `HookLine { status, permission, identity }`, each
optional. The provider tables stay data-driven: one `match` per provider on
the event name, with the fixtures as the contract.

### Decision: scrollback comes from tmux, not a byte stream

Today every PTY chunk is appended to a 256 KB buffer on the main actor, saved
on a 2-second debounce, and rewritten whole with every session save
(B13–B15). For a tmux-wrapped session, tmux already holds the history
(`history-limit 50000`) for as long as the agent can still be alive. The app
copy only matters after the server is gone: a reboot, or reading an ended
session later.

So the core captures it from tmux: `capture-pane -p -e -J -S -` when the pane
dies, at orderly shutdown, and before the tmux server is restarted. It writes
the result through a scrollback-only update, never through a session save.
Sessions that fell back to running without tmux keep no history across
restarts. They are rare, and without tmux the process dies with the app
anyway.

This removes the PTY → store byte path, which Linux would otherwise need
before its terminal widget even owns the PTY.

### Decision: one store writer, the whole database at once

The Rust store owns every table in `flotilla.sqlite` (sessions, projects,
Kanban, review comments, attribution) plus `permissions.sqlite`. A partial
switch would mean two writers for one file. It reproduces GRDB's migration
ledger exactly: the `grdb_migrations` identifiers in their registration order,
v14 before v13. It adds no Rust-only migration in this slice. It refuses a
database that carries an identifier it does not know, without touching it.
GRDB silently opens such a database today.

Mac settings keep their storage, the JSON blob in UserDefaults under
`com.flotilla.appSettings`. Swift hands the bytes to Rust and gets them back.
Linux keeps the same JSON in `$XDG_CONFIG_HOME/flotilla/settings.json`. One
schema, two byte stores.

## Bug ledger

Found while reading for this plan. **Confirmed** means the code plainly does
it. **Suspected** means a reproducing test comes first. Numbering continues
the runtime ledger.

| # | Finding | Status | Where | Plan |
|---|---|---|---|---|
| B11 | Reattaching to a live agent (every app restart) runs the fresh-launch hook setup. It truncates the event and display files and deletes the companion's queued Cursor follow-ups and Antigravity prompts for an agent that is still running. Events written while the app was closed are lost. | Fixed (S1) | `SessionProcessManager.start` passes `reattaching: hasLiveTmuxSession` to `CoreHooks.prepareHooks` before `onHooksPrepared` arms `RustHookTailer` | S1 preserves side files and appends/tails from EOF (`testB11_ReattachToLiveTmuxPanePreservesQueuedPromptsAndTailsFromEnd`, `hooks::tests::tailer_handles_utf8_splits_atomic_replacement_and_reattach_b11`). |
| B12 | A failed restore clears and saves `agentSessionID` for any error except `conversationAlreadyActive`. A missing executable, a protected-folder denial, a PTY start failure or a cancellation permanently loses the link to the provider conversation. | Fixed (S3) | `core/flotilla-core/src/session/lifecycle.rs` (`can_retry_restore_error`, `is_missing_conversation_output`), `AppStore.restoreSession`, `AppStore.handlePotentialResumeExit` | S3 keeps `agentSessionID` on binary missing, folder access denied, PTY start failure, cancellation, `conversationAlreadyActive` and unmatched crashes; it clears and retries fresh only on a non-zero exit whose output carries the provider's missing-conversation message (`testB12_FailedRestorePreservesAgentSessionIDForNonConflictAndStartupErrors`, `testB12_MissingConversationOutputMatchesProviderFixtureOnlyOnNonZeroExit`, `session::tests::b12_*`). |
| B13 | Both save paths refuse a shorter scrollback. Once the ring buffer trims after a longer save, later saves are refused until the buffer grows past that length again, so the persisted history is stale. Every session save also reads and rewrites the whole blob. | Fixed (S2 store, S3 capture) | `core/flotilla-core/src/store/`, `core/flotilla-core/src/session/lifecycle.rs` (`capture_tmux_scrollback`), `SessionProcessManager.captureTmuxScrollback` | S2 fixed the store half; S3 replaces byte streaming with `tmux capture-pane -p -e -J -S -` on exit and shutdown, and non-tmux sessions persist no scrollback (`session::tests::b13_*`, `SessionShutdownAndInitialSizeTests`). |
| B14 | The scrollback save is a debounce that restarts on every chunk. A session with continuous output, such as a spinner, never saves while it runs. | Fixed (S3) | `SessionScrollbackStore` deleted | The debounce no longer exists; scrollback is captured from tmux on exit/shutdown (`session::tests::b13_b14_b15_*`). |
| B15 | Trimming keeps the last 256 KB by bytes, which can start the replay mid UTF-8 sequence or mid escape sequence. | Fixed (S3) | `core/flotilla-core/src/session/lifecycle.rs` (`truncate_scrollback_tail`) | tmux returns whole lines; the tail cap trims on a UTF-8 boundary (`session::tests::b13_b14_b15_truncate_scrollback_preserves_utf8_tail_and_tmux_capture_works`). |
| B16 | `loadAll` silently skips undecodable session rows. Startup then treats their tmux sessions as orphans and kills them, ending a running agent the user can no longer see. A newer build's enum value is enough to trigger it. | Fixed (S2) | `core/flotilla-core/src/store/records.rs` (`decode_session_row`), `AppStore.restoreSessions` | S2 returns a visible `isUnreadable` placeholder preserving the row ID and spares it in `reapOrphanTmuxSessions` (`testB16_LoadAllEmitsUnreadablePlaceholderAndSparesLiveTmuxPane`, `store::tests::b16_undecodable_session_loads_as_unreadable_placeholder_preserving_id`). |
| B17 | Corruption detection accepts any `NSError` whose code is 11 or 26, whatever its domain, and then moves the database aside. | Fixed (S2) | `core/flotilla-core/src/store/mod.rs` (`is_sqlite_corruption_error_code`), `CoreStoreBridge.isCorruptionError` | S2 matches only `SQLITE_CORRUPT` (11) and `SQLITE_NOTADB` (26) on SQLite/`StoreError::Corruption` errors (`testB17_CorruptionClassificationMatchesOnlySQLiteCorruptionCodes`, `store::tests::b17_corruption_recovery_moves_files_but_permission_denied_fails_closed`). |
| B18 | A settings payload that fails to decode, for example one value from a newer build, loads as defaults. The next save then overwrites the user's stored settings with those defaults. | Fixed (S2) | `core/flotilla-core/src/settings.rs` (`decode_settings_bytes`, `encode_settings_bytes`), `UserDefaultsSettingsStore` | S2 decodes field by field with per-field fallbacks, merges known keys on save while keeping unknown keys, and refuses to overwrite undecodable payloads (`testB18_UnknownEnumInSettingsPreservesValidFieldsAndUnknownKeys`, `settings::tests::b18_unknown_enum_preserves_valid_fields_and_unknown_keys_and_corrupt_is_never_overwritten`). |
| B19 | Codex discovery reads the runtime descriptor from the default support directory instead of the injected one. Tests and isolated instances look in the wrong place. | Fixed (S3) | `SessionMetadataMonitor` (`supportDirectory`), `core/flotilla-core/src/session/lifecycle.rs` | Discovery uses the injected support directory (`session::tests::b19_and_b20_*`, `testB19_B20_B23_*`). |
| B20 | Discovery only accepts conversations created after `session.createdAt`. After a restart with a fresh context, a newer unrelated conversation in the same directory, such as one started by hand, can be adopted and later resumed. | Fixed (S3) | `SessionMetadataMonitor.discoverySince`, `discovery_since_ms` | Discovery is bounded by `max(createdAt, launchStartedAt)` (`session::tests::b19_and_b20_*`, `testB19_B20_B23_*`). |
| B21 | Hook lines are appended by shell `printf … >> file` from concurrently running async hooks. A large payload, such as `PostToolUse` carrying a whole written file, may be split into several writes and interleave with another line. Both events are then dropped. | Fixed (S1) | `core/flotilla-core/src/hooks/config.rs` (`python_forward_script` with `/usr/bin/python3 -I`, `fcntl.flock(LOCK_EX)`, full write loop, AF_UNIX) | S1 replaces `printf >>` and `/usr/bin/nc -U` (`testB21_ConcurrentLargeClaudeHookPayloadsStayValidJSONL`, `hooks::tests::concurrent_large_hooks_and_antigravity_edge_inputs_b21_b22`). |
| B22 | The Antigravity wrapper builds JSON with `printf '{"event":"%s","payload":%s}'`. Empty or multi-line stdin produces invalid or split lines, and the event is lost. | Fixed (S1) | `core/flotilla-core/src/hooks/config.rs` (`antigravityWrapperScript`) | S1 parses stdin via `json.loads` (`{}` fallback) and compacts to one JSON line (`testB22_AntigravityWrapperProducesValidSingleLineJSONForEmptyAndMultilineStdin`, `hooks::tests::concurrent_large_hooks_and_antigravity_edge_inputs_b21_b22`). |
| B23 | Transcript discovery keeps polling for 30 minutes per session, even after a hook has reported the conversation ID. | Fixed (S3) | `AppStore.scheduleTitleSync`, `should_continue_metadata_discovery` | Polling stops once a hook or the Codex app server reports the identity; a fresh-context restart clears the flag so the new conversation is rediscovered (`testB19_B20_B23_*`). |

## Phases

Each phase ends green: Rust tests on macOS and the Linux VM, the package
tests, and `make test`. It is committed and pushed to the branch.

**S0: Characterize.**
- A hook corpus per provider: recorded JSONL lines, taken from
  `docs/providers/` and real captures, each with the expected status,
  waiting reason, permission and identity. The existing receiver tests seed
  it. Swift runs it through `HookEventReceiver`; S1 runs it through Rust.
- Golden provider configuration: Claude's `--settings` JSON, Codex's
  `--config` arguments, and the Antigravity, Cursor and OpenCode files after a
  merge into an existing user file, malformed files included.
- Database fixtures generated by the Swift app: a pre-v13 database, a
  populated v18 database with a live WAL, and one carrying an unknown
  migration identifier.
- Settings fixtures: the current payload, a pre-version-stamp payload, and one
  with an unknown enum value.
- Reproductions for B12, B13, B16, B17, B18, B21 and B22.

**S1: Hooks.**
- `hooks/events.rs`: one parse per line into `HookLine`, plus the tailer
  (identity- and truncation-aware, armed before launch).
- `hooks/config.rs`: launch arguments, shared-file merges under the existing
  advisory lock, wrapper scripts, and the fresh-versus-reattach preparation.
- The Mac's `HookCoordinator` consumes the Rust tailer. The Swift receiver,
  writer and screen-heuristic copies are deleted.
- Fixes B11, and B21/B22 if reproduced.

**S2: Store and settings.**
- `store/`: rusqlite with WAL, a 5-second busy timeout and immediate write
  transactions. It reproduces the migration ledger, has typed errors,
  refuses databases from newer builds unchanged, and keeps the
  corruption-recovery semantics. Scrollback has its own update; session saves
  exclude it.
- `PermissionLogStore` with pruning.
- `settings.rs`: one serde schema with per-field defaults and preserved
  unknown keys.
- The Mac's `SessionRepository` and settings store become thin adapters over
  Rust. Their protocols stay because view models and tests use them until M4.
- Fixes B13 (store half), B16, B17 and B18.

**S3: Session orchestration.**
- `session/status.rs`: the arbiter, the waiting-notification gate and the
  status machine behind one function that every source (screen, hook, Codex
  app server, pane exit) goes through, with the trace attached.
- `session/lifecycle.rs`: create (worktree and branch from R2), start,
  restore policy, restart, delete with side-file cleanup, and handoff
  probation. It also covers discovery and scrollback capture.
- `core.rs`: the commands, ordered events and snapshot that both UIs read.
  A snapshot plus subscription cannot miss a change. Commands return
  correlated results or typed errors.
- The Linux integration test drives all of it through `Core`.
- The Mac calls the Rust status funnel and restore policy now, so each
  decision has one implementation. Moving `AppStore` onto core events stays
  in M4.
- Fixes B12, B13 (capture half), B14, B15, B19, B20 and B23.

**S4: Exit check.**
- The M2 exit test on the Linux VM: an isolated tmux server, a scripted
  provider writing hook lines, and create → observe hook status → server
  restart → restore → delete. Failure paths: missing tmux, an unwritable
  event directory, a locked database, and a database from a newer build.
- The documented manual test with a real installed provider on Linux and on
  the Mac (isolated Ephemeral), recorded in `docs/providers/`.

## Final report per phase

Each phase closes with a short report covering:
- what moved to Rust, with Swift and Rust line counts against the targets;
- tests added;
- the **bugs section**, always present: every ledger entry touched, plus
  anything new, marked fixed (test), open (reason) or not a bug (evidence).

## Resolved decisions

- **Scrollback without tmux:** dropped across restarts. Only tmux-wrapped
  sessions capture scrollback (`tmux capture-pane -p -e -J -S -`).
- **Settings storage:** the Mac stays in UserDefaults
  (`com.flotilla.appSettings`); Linux uses `$XDG_CONFIG_HOME/flotilla/settings.json`.
- **Restore after B12:** retry fresh only on a non-zero exit with the
  provider's explicit missing-conversation message: Claude
  `No conversation found with session ID:`, Codex `No saved session found with ID`,
  OpenCode `Session not found:` or `Invalid session ID:`.
