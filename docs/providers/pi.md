# Pi

| | |
| --- | --- |
| Binary | `pi` (`AgentKind::Pi`, storage key `pi`) |
| Valid through | **1.12.0**, verified 2026-12-29 on macOS: live probe of launch, model list, trust question, goal delivery, tool runs, cancel, failed run, `/new`, resume and quit, with a stub model provider in an isolated profile. The `live_pi` test also passed on Linux ([record](../linux-verification.md)) |
| Primary sources | [CLI](https://github.com/earendil-works/pi/blob/v1.12.0/packages/coding-agent/docs/cli.md), [extension events](https://github.com/earendil-works/pi/blob/v1.12.0/packages/coding-agent/docs/extensions.md), [session format](https://github.com/earendil-works/pi/blob/v1.12.0/packages/coding-agent/docs/session-format.md); captured records and screens in `FlotillaUnitTests/ProviderFixtures/pi/` |
| Code | `core/flotilla-core/assets/flotilla-pi.ts`, `hooks/pi.rs`, `session/lifecycle/pi.rs`, `agents/descriptor.rs`, `parse_pi_model_table` in `agents/models.rs`; end-to-end test `tests/pi_session.rs` |

Flotilla runs the user's own `pi` in tmux. Pi keeps its login, model calls,
tools and conversation tree. A small extension, loaded for that one process,
tells Flotilla which conversation is open and what Pi is doing.

## Launch & configuration

| What | How | Evidence |
| --- | --- | --- |
| Extension | `--extension <support>/hooks/flotilla-pi.ts`, per process. Pi's user and project settings are never edited. Without `FLOTILLA_HOOK_EVENT_FILE` and `FLOTILLA_PI_LAUNCH_ID` it does nothing | **Verified** |
| New conversation | `--session-id <uuid>` | **Verified** |
| Resume | `--session <path>`, after Flotilla checked that the file's header has the saved ID and this checkout. Never by recency | **Verified** |
| Model / effort | `--model <provider/model>`, `--thinking <level>`; omitted for **Default**, and always omitted on resume because Pi restores both | **Verified** |
| Host instructions | `--append-system-prompt` | **Verified** |
| Plan mode, permission bypass | none: Pi has neither. The toggle is hidden, and the core refuses a Plan launch or a typed `/plan` | code |
| First prompt | pasted (bracketed) once Pi reports `ready`, followed by `Enter`. Never on argv, where Pi reads a leading `@` as a file | **Verified** for `@…`, `-x …`, multiline and Unicode |

Delivery rules for the first prompt:

- It is sent once. A `goal_sent` record is written *before* typing, so a crash
  in between leaves a goal to send by hand, never one that runs twice.
- It is never typed while the trust question or another dialog is open, and
  never on resume.
- A goal starting with `!` is sent as `Goal: !…`, because Pi would run it as a
  shell command.
- If Pi starts a run before the goal was sent, the goal is dropped with a message.

Plain `send-keys` is not an option: typed `@README` opens file completion, which
swallows the `Enter` (**Verified**).

## Status: hooks

Each line is `{"flotilla_pi":1,"launch":…,"event":…,"session":…}` plus the fields
below. Records contain no prompts, replies, tool arguments, tool results or error
texts. Lines with another version or launch ID are ignored.

*Identity* means `file`, `cwd`, `leaf`, `model`, `thinking` and `idle`.

| Record | Pi event | Fields | Flotilla status |
| --- | --- | --- | --- |
| `session_start` | `session_start` | `reason`, identity | none; updates the saved conversation |
| `ready` | `resources_discover` | `idle` | `readyForReview`, or `working` while a goal is about to be sent |
| `agent_start` | `agent_start` | identity | `working` |
| `tool_start` / `tool_end` | `tool_execution_start` / `_end` | `tool`, `error` | `working` |
| `agent_settled` | `agent_settled` | `outcome`, identity | `completed` → `readyForReview`; `aborted` → `readyForReview` without a "finished" notice; `error` → `waitingForInput` |
| `ui_prompt_start` | same | `kind` | `waitingForInput` / `question` |
| `ui_prompt_end` | same | `idle` | back to `working` or `readyForReview` |
| `compact_start` / `compact_end` | `session_before_compact` / `session_compact`, `session_compact_failed` | identity on end | `working`, then as `idle` says |
| `state` | `model_select`, `thinking_level_select`, `session_tree` | identity | none; updates model and effort |
| `session_shutdown` | same | `reason` | none; no prompts until the next `ready` |

Flotilla adds two records of its own: `launch` (first line, with `goal`) and
`goal_sent`.

If nothing arrives within 20 seconds, a message says so and the screen provides
the status. An open trust question extends the wait.

## Status: screen

Read only until the extension has reported.

| Signal | Status | Evidence |
| --- | --- | --- |
| `Trust project folder?` with `enter select` | `waitingForInput` / `permission` | **Verified** — `screens/trust-prompt.txt` |
| rule line `── … Working ─` | `working` | **Verified** — `screens/working.txt`, `working-tool.txt` |
| two bare rules, no `enter select` | `readyForReview` | **Verified** — `screens/idle.txt`, `interrupted.txt` |

## Dialogs

| Dialog | Detected by | Answered |
| --- | --- | --- |
| Project trust | screen: Pi asks before it loads any extension | in the terminal |
| Extension dialogs (select, confirm, input) | `ui_prompt_start` | in the terminal |

Neither gives Flotilla authority to answer. The phone shows "Needs the terminal"
and no approval buttons. Messages are refused while a dialog is open.

## Sessions & transcripts

| What | How | Evidence |
| --- | --- | --- |
| Storage | JSONL, one file per conversation; the first `session` entry has `id` and `cwd` | **Verified** |
| Saved path | stored only once the file exists: Pi writes it with the first message. Before that, a relaunch uses `--session-id` with the same ID | **Verified** |
| `/new`, `/resume` | a new `session_start`; Flotilla follows it if the checkout is the same | **Verified** for `/new` |
| Conversation of another checkout | the saved conversation is kept, a message explains it, and prompts are refused until Pi is back | unit test |
| Failed restore | the session is Crashed and keeps its saved conversation. The user can bring the file back and restart, or choose **Start New Conversation** (Linux: **Restart fresh**) | end-to-end test |
| Deleting a session | leaves Pi's conversation file in place | code |

## Models & effort

| Query | Parsed as | Evidence |
| --- | --- | --- |
| `pi --list-models` | table, columns found by header name; the slug is `provider/model`, also for IDs containing `/`. Decides which models are listed; Flotilla puts the newest version of each family first (`pi_model_order`) | **Verified** — `AgentFixtures/cli/pi-list-models.txt` |
| `pi --mode rpc --no-session --no-extensions`, stdin `{"type":"get_available_models"}` | `name` becomes the label (`Claude Opus 5.6`). A name shared by several models keeps the slug beside it; models without a name, such as those from extensions, show the slug | **Verified** — live, December 29, 2026 |

Empty, slow or changed output leaves **Default** (Pi's own choice) and is asked
again after 15 seconds. Flotilla has no static model list for Pi and does not
claim that a login covers a model.

Effort levels offered: Off, Minimal, Low, Medium, High. `xhigh` and `max` are
shown when Pi reports them but not offered, because support differs by model.
**Default** passes no flag and is not the same as **Off**.

The session shows the model and level Pi reports, after its own clamping. A new
conversation started from that session uses those values.

## Fixtures

`FlotillaUnitTests/ProviderFixtures/pi/`: 12 hook records and 6 screens. The
records were captured before `ready` gained `idle` and `agent_start` gained the
identity fields; both are covered by `tests/pi_session.rs`.

## Update checklist

1. `Scripts/provider-snapshot.sh pi`; compare the flags in the launch table.
2. `cargo test --manifest-path core/Cargo.toml -p flotilla-core --test pi_session`,
   then the same story against the real CLI:
   `FLOTILLA_LIVE_PI=$(which pi) cargo test … --test pi_session -- --ignored`.
   It uses a temporary Pi profile, repository and tmux server, and a stub model.
3. Trust question still shown before extensions load, with the same text?
4. `--session` on a missing path still starts an empty conversation? That is why
   the file is checked first.
5. `--list-models` header names and RPC `get_available_models` fields (`provider`, `id`, `name`) unchanged?

## Open items

- No handoff from or to Pi, and no **Fork into Worktree**.
- No transcript or approvals on the phone. A failed run counts as waiting, so
  the phone asks for the terminal.
- No token, context or cost figures.
- Real provider logins were not exercised; the probe used a stub model.
- Compaction, `/tree` and `/resume` events are wired from Pi's documentation
  and source (**Documented**), not observed.
