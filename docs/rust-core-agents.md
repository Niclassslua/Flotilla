# AgentKit → Rust (`agents`): plan

First slice of M2 in [rust-core.md](rust-core.md). AgentKit decides how each
agent CLI is launched, which models and effort levels it offers, and how its
sessions are found. Linux needs all of it, and it is mostly pure logic.

The port is also a cleanup. Flotilla's scope keeps growing, and agent
knowledge has spread across AgentKit, `SessionProcessManager`, the create-session
UI and TranscriptKit. The aim: **one place per agent fact, fewer moving
parts, the known bugs fixed, and no lost features.**

## Ground rules

1. **Pin behavior before changing it.** Every phase starts by recording what
   the Swift code does today (golden fixtures), not what we think it does.
2. **Port exactly, then fix in separate commits.** A port commit keeps parity
   green. Each bug fix or simplification that changes output is its own commit
   with its own test, and is listed under *Intentional differences* below.
   That keeps every change reviewable and bisectable.
3. **Nothing disappears silently.** Before a phase lands, every caller of the
   Swift API it replaces is listed and checked off. Before deleting a
   behavior, record why it is dead (no caller, unreachable, superseded).
4. **Simple means fewer concepts, not fewer lines.** No protocol with one
   implementation, no overload families, no `switch agent` outside the
   descriptor table. Each agent quirk sits next to its data with a link to
   `docs/providers/`.
5. **AgentKit is macOS-only** (iOS never links it), so it can be deleted
   outright once ported. Unlike TranscriptKit, no Swift twin stays behind.

## What is there today

| File | Lines | Role | Calls out to |
|---|---|---|---|
| `AgentDescriptor.swift` | 389 | Per-agent data: flags, effort levels, fallback models, resume strategy | — |
| `AgentKit.swift` | 271 | `CLIAgentProvider.launchPlan`: argv, environment, initial input | ProcessKit (PATH) |
| `ModelCatalog.swift` | 1,150 | Fetches model lists from CLIs, parses 5 output formats, display names, Antigravity/Cursor grouping, static fallbacks, cache actor | Subprocesses |
| `EffortCatalog.swift` | 146 | Effort options, labels, clamping, hints | Descriptor |
| `*SessionProvider.swift` (5) + registry | ~1,030 | Find an agent's sessions and titles in its own storage or API | Files, OpenCode HTTP |
| `AntigravityWorkspaceTrust.swift` | 147 | Writes Antigravity's trusted-workspace settings | Files |
| `TitleSynthesizer.swift` | 89 | Session title from a prompt | — |

App-side agent knowledge that belongs with it:

- `SessionProcessManager` appends hook arguments, Claude's `--name`, and host instructions to the plan.
- `HostAppAwareness.launchArguments` holds per-agent flags for those instructions.
- `SessionLaunchPreview.renderCommand` re-derives flags for the create-session preview.
- `AntigravityModelEffortCoordinator` and the model picker resolve model plus effort into a slug.
- `SessionMetadataMonitor` runs a three-way discovery cascade.

Test coverage: `FlotillaUnitTests` holds about 60 tests (ModelCatalog 21, session
providers 15, launch plans spread over `FlotillaUnitTests`, `ProcessKitTests` and
`RealPipelineReproTests`, and the preview).

## Problems found

Found by reading the code. **Confirmed** means the code plainly does it.
**Suspected** means it looks wrong but needs a reproducing test before we
change anything.

1. **The launch command is built in three places, and they disagree.**
   (Confirmed)
   - `CLIAgentProvider.launchPlan` builds most of the argv.
   - `SessionProcessManager` appends hooks, `--name` and host instructions afterwards.
   - `SessionLaunchPreview.renderCommand` rebuilds flags on its own.

   Results:
   - The preview gates effort on `agent.supportsEffortSelection`, while the launch gates it on `descriptor.effortLevels`. So the preview shows `claude --effort minimal`, which the launch drops.
   - The preview leaves out plan-mode flags, the user's extra arguments, `--trust` and resume flags.
   - Its doc comment says the goal "is delivered to the PTY rather than passed as an argument". In fact it is passed as an argument (`promptFlag`).

   *Fix:* one `launch_plan` that takes every input (hook arguments, title, host instructions) and returns the final argv. The preview renders that plan with the goal elided.

2. **Agent quirks live in `switch kind` blocks outside the descriptor.**
   (Confirmed)
   - Plan-mode flags (`--permission-mode plan`, `--mode plan`, `--agent plan`, `--plan`).
   - Cursor's `--trust`.
   - Claude's `--name`.
   - The host-instruction flags.
   - Codex's `/plan` delivery.

   Adding or updating an agent means hunting through four files. *Fix:* make these descriptor fields, so a new agent is one table entry.

3. **Two session-discovery systems with opposite rules.** (Confirmed in code;
   misfire suspected)
   - AgentKit's providers pick the most recently *modified* session whose folder name matches loosely: `name.contains(workingDirectory.lastPathComponent)`, plus a `standardizedFileURL` path.
   - TranscriptKit's `discoverSession` picks the earliest session *created* after launch whose recorded cwd matches exactly.

   `docs/session-handoff.md` and the transcript codecs explain why the first rule resolves to another session when two share a worktree. Also, `contains("app")` matches `my-app-2`. `SessionMetadataMonitor` tries the providers first.

   *Fix:* find the session id only through the transcript codecs (already in Rust, already tested); providers shrink to "title for this id". This changes behavior, so it comes with a reproducing test, a log of which path wins today, and a separate phase.

4. **Claude's directory slug is implemented twice.** (Confirmed)
   - `ClaudeSessionProvider.slugVariants` guesses five variants, some from older Claude releases.
   - `claude_project_slug` holds the rule measured on 2.1.291.

   Keep one, plus the scan by filename that already handles drift.

5. **API weight with no payoff.** (Confirmed)
   - `AgentProviding` has a single implementation.
   - `launchPlan` has four overloads.
   - `CLIAgentProvider.init(kind:binaryName:)` ignores `binaryName`.
   - `AntigravityModelGroup` also models Cursor's families.
   - `ModelCatalog.swift` mixes five concerns in 1,150 lines.

6. **Effort facts in three places.** (Confirmed)
   - `AgentKind.supportsEffortSelection` in SessionKit.
   - `descriptor.effortLevels`.
   - `AgentEffortCatalog`.

   They already disagree in item 1. Derive the first and third from the descriptor.

7. **`TitleSynthesizer` rewrites literal `\n` text into line breaks.**
   (Suspected) A prompt that mentions the two characters `\n` (code, a regex) gets cut at that point. Check the history for why it was added, then keep the fix narrow.

8. **macOS-only assumptions.** (Confirmed) `augmentedPATH` adds macOS
   directories (Homebrew and the like). Linux needs its own list, and the descriptor's binary names and config paths need checking on Linux (M3 already plans that).

## Target shape

One Rust module, `agents/`, roughly 1,500 lines against 3,300 Swift today:

- `descriptor.rs`: the table. One `AgentDescriptor` per agent, including the fields from item 2. It is the only `match` on `AgentKind` in the module.
- `launch.rs`: `launch_plan(&LaunchRequest) -> LaunchPlan`. Pure; every input is a field, including hook arguments, title and host instructions. Same plan for running, previewing and the startup check.
- `effort.rs`: options, labels, clamping and hints, all derived from the descriptor.
- `models/`: one parser per CLI output format, display names, family grouping (one `ModelFamily` type for Antigravity and Cursor), static fallbacks.
- `fetch.rs`: runs the CLI with a timeout and falls back statically. Needs the process runner, so it lands with M2's runner slice.
- Session titles by id per agent (after item 3); Antigravity workspace trust; title synthesis.

The Mac UI gets these through the FlotillaCore bridge. `SessionProcessManager`, the preview, the startup check and the model picker each call one function instead of assembling pieces themselves.

## Phases

Each phase ends green, with the Mac app switched over and committed. Parity
tests live in `Packages/FlotillaCore/Tests` as before.

**P0: Characterize (no behavior change).**
- A launch-plan matrix recorded from the Swift code as JSON fixtures covering:
  - every agent;
  - plan and act modes;
  - every resume intent;
  - model empty, padded or set;
  - every effort level, including ones the agent rejects;
  - goal empty, blank, multi-line or with quotes;
  - user extra arguments;
  - configured binary path;
  - `TERM` absent or `dumb`.
- The *final* argv from `SessionProcessManager`, including hooks, title and host instructions, in the same matrix.
- CLI output fixtures, captured from the CLIs installed here and scrubbed of anything personal:
  - `claude` initialize;
  - Codex's model catalog;
  - `opencode models --verbose`;
  - `agy` model and effort listings;
  - Cursor's `/model`.

  `make provider-check` records which versions they came from.
- Item 3: a test with two sessions in one worktree for each discoverable agent. Plus a debug log of which discovery path answered, kept for a few days of real use.

**P1: Descriptors and launch plans.**
- Port the descriptors and `launch_plan` exactly; the matrix is the parity test.
- Then, as separate commits: items 2 and 5 (descriptor fields, one entry point), and item 1 (`SessionProcessManager`'s additions move into the request; the preview and startup check use the same plan).
- Property tests:
  - no empty argv tokens;
  - at most one model flag and one effort flag;
  - no goal on resume;
  - plan flags only on a fresh start;
  - an effort flag only for levels the agent lists.
- Smoke test: every flag we emit appears in the installed CLI's `--help` (opt-in, like the live Antigravity test).

**P2: Effort and model catalog (pure part).**
- Parsers, display names, grouping and fallbacks, with parity on the captured fixtures plus seeded random input.
- Then item 6 and the `ModelFamily` rename.
- The picker and companion snapshot read groups from Rust.

**P3: Fetching.** Runs with the M2 process runner: timeouts, fallback,
OpenCode subscription scoping. The cache can stay a Swift actor until M4.

**P4: Discovery consolidation (item 3).** Behavior change, gated on P0's
evidence.
- Ids come from transcript discovery (plus Codex's app-server path while it earns its keep).
- Providers become title lookups by id.
- The two-sessions test must pass for every agent.
- Delete item 4's slug variants.

**P5: The rest.** Antigravity workspace trust; `TitleSynthesizer` with item
7 decided; Linux PATH list (item 8).

**P6: Delete Swift AgentKit.** Remove the package, its project references,
the dead overloads and the app-side duplicates. Done means:
- `git grep AgentKit` hits only the history docs;
- the matrix and fixtures still pass against Rust;
- `make test` is green;
- a manual run of each installed agent (fresh, resume, plan mode, model and effort, handoff) behaves as before.

## Intentional differences

Filled in as the fixes land: what changed, why, and the test that pins it.

| Change | Reason | Test |
|---|---|---|
| `SessionLaunchPreview.renderCommand` uses Rust `launch_plan` (goal elided) | Drops unsupported efforts (e.g. `minimal` on Claude) and includes plan-mode flags, `--trust`, and extra args so preview matches launch (item 1) | `SessionLaunchPreviewTests.testCommandIncludesModelAndOmitsUnsupportedEffort` |
| Consolidated discovery uses transcript IDs + title lookup by ID | Eliminates mtime / loose folder-basename misfires when multiple sessions share a worktree (item 3, item 4) | `discovery::tests::two_sessions_in_one_worktree_picks_correct_session_and_title` |
| `TitleSynthesizer` leaves literal `\n` / `\r` text intact | Prevents prompts mentioning `\n` (code, regex) from being truncated at that escape (item 7) | `title::tests::preserves_literal_backslash_n_in_code_prompts` |
| Antigravity discovery rejects a conversation whose recorded workspace (summary index or log) is another directory; unknown workspace still accepted | The consolidated path had dropped the old provider's workspace check, so two Antigravity sessions in different worktrees could swap conversations. Also covers handoff, which uses the same codec | `transcript::antigravity::tests::discovery_skips_conversations_from_other_workspaces` |
| Model-fetch timeout kills the CLI's whole process group and stops waiting at the deadline | Killing only the direct child left spawned children holding the output pipes, so a hung CLI blocked past the timeout | `agents::fetch::tests::timeout_holds_when_a_spawned_child_keeps_the_pipes_open` |

## Open questions

- **Discovery (P4):** does any agent still need the catalog providers to find
  ids, rather than titles? Antigravity registers a conversation only after
  titling it, which argues for transcripts. P0's log answers this.
- **Static model lists** go stale with every upstream release. Keep them in
  code with a date, or move them to a data file that `provider-check` can flag?
- **`TitleSynthesizer`'s `\n` handling** (item 7): intended for some agent's
  escaped output, or an accident?
