# Session sharing

A Flotilla user can share a session with a teammate who has access to the same
git repository. The teammate can **read** it in a read-only window, or **take
it over**: a new session in a new worktree with the sender's code — commits
not yet pushed, uncommitted and untracked files — and the conversation
resumed in the agent of their choice.

There is no Flotilla server. The repository's `origin` is the transport, `gh`
supplies the GitHub login and an optional pull request comment.

The logic lives in the Rust core (`core/flotilla-core/src/share/`), so the Mac
and Linux apps write and read the same shares: a Mac share opens on Linux and
the other way round. The Mac calls it through UniFFI; Linux links it directly. Design
decisions and their reasoning: `Ideas/multiplayer/specs.md` (local) and the
research under `Ideas/multiplayer/research/`.

## The verbs

| Verb | Where | Result |
|---|---|---|
| Share Session… / Update Share… | session context menu, palette | Snapshot pushed to `refs/flotilla/shares/<login>/<slug>-<id>`; optional comment on the PR picked in the sheet (the branch's PR by default) |
| Unshare | session context menu | Ref deleted on `origin`, PR comment deleted |
| Import Shared Session… | project context menu, palette | Lists the project's `origin` shares: **View** or **Take Over…** |
| Open Shared Session… | palette | Any repository URL or `owner/repo`; **View** only |
| View | import list (button, double-click) | Read-only transcript window with search |
| Take Over… | import list, viewer | New session, worktree and branch `<headBranch>-<login>` |

Shared sessions show a "Shared" badge on their sidebar row; taken-over
sessions show a "from @sender" badge. Deleting a still-shared session warns that
the share stays on `origin`.

Marking a project **Collaborative Project** (project context menu, or the share
success screen) makes an open PR on a worktree session's branch show a "share
this session?" banner, once per PR, when the agent isn't working and the session
isn't already linked to a PR. PR state comes from `CIStatusStore`'s polling, so
the banner can lag by up to its settled interval. It never shares by itself.

## Data flow

```text
sender                                             recipient
──────                                             ─────────
ShareService.prepare
  Transcripts.read_for_share  (which transcript, since last compaction)
  SecretRedactor              (secrets → [REDACTED:rule], paths → <worktree>/<home>)
ShareService.publish
  encode_transcript + ShareManifest
  Git::create_share_snapshot  (private index, parent = HEAD)
  Git::push_share --force ─── origin: refs/flotilla/shares/… ───┐
  gh::upsert_comment (PR)                                       │
                                     Git::fetch_shares ◄────────┘  (+refs/flotilla/shares/*:refs/flotilla/remote-shares/*)
                                     Git::share_file(manifest/transcript)
                         View:       Mac TranscriptUI rows / Linux ui/share.rs viewer
                         Take over:  Git::check_out_share (worktree add + reset --mixed HEAD~1)
                                     resolve <worktree> → handoff marker → handoff writers
                                     → app saves the session and resumes it
```

`SessionShareService` (sender) and `SharedSessionImporter` (recipient) live in
`Flotilla/Services/Sharing/`. Both return what changed and let `AppStore` save
it, the same shape as `HandoffService`.

## Refs

- Remote: `refs/flotilla/shares/<login>/<slug>-<shareID>`. `login` is the
  lowercased GitHub login, `slug` the session title as branch names slugify
  it (≤ 40 chars), `shareID` 8 hex characters minted at first share and kept
  across re-shares.
- Local mirror: `refs/flotilla/remote-shares/…`.
- Outside `refs/heads` and `refs/tags`: GitHub shows them in no branch list or
  PR, and a plain `git fetch` or `git clone` never downloads them (verified on
  github.com, 2026-11-06/07).
- One ref per session, force-pushed on re-share. Unshare is `git push --delete`;
  a ref that is already gone counts as success. GitHub may keep unreferenced
  objects for a while — treat a share as published.

## Package (`flotilla-share/1`)

The snapshot commit's tree is the sender's worktree as on disk plus:

```
.flotilla-share/
├── manifest.json      ShareManifest — sender, session, code (head, branch, dirty, PR), transcript stats, redaction counts
└── transcript.jsonl   flotilla.session/1 — one CanonicalEntry per line
```

The transcript is not gzipped: git already zlib-compresses every blob, and a
plain file stays readable with `git show <ref>:.flotilla-share/transcript.jsonl`.
`toolUse.input` is base64 so the provider's raw JSON bytes round-trip exactly.
Timestamps carry milliseconds. Unknown line types and manifest fields are
ignored; a `format` with a different major version is listed greyed out
("Shared with a newer Flotilla").

## Snapshot without touching the sender

`Git::create_share_snapshot` builds the commit with a private index:

```sh
GIT_INDEX_FILE=$tmp/index                 # seeded from a copy of the real index (stat cache)
git add -A                                # worktree state: untracked in, ignored out, deletions recorded
git write-tree                            # compared to HEAD^{tree} → hasUncommittedChanges
git hash-object -w <file>                 # manifest + transcript blobs
git update-index --add --cacheinfo 100644,<blob>,.flotilla-share/…
git commit-tree <tree> -p HEAD -m "Flotilla share <id>: <title>"
```

The real index, `HEAD`, branch, stash and files are never written — asserted
byte-for-byte by the `git::share` tests and the live test. Pushing the snapshot also
pushes its ancestry, so commits the sender never pushed travel with it.
A worktree that already contains `.flotilla-share/` is refused.

Take-over reverses it: `git worktree add -b <branch> <dest> <snapshot>`, then
`git reset --mixed HEAD~1` (the branch sits on the sender's `HEAD`, their
changes are unstaged; staged-vs-unstaged is not preserved) and the package
folder is removed. Failure at any step removes the worktree, the branch and
any written agent state.

## Redaction

`SecretRedactor` (`share/redact.rs`) runs over every string in the transcript —
messages, tool inputs (as JSON text), tool output, notes — and the manifest's
goal. Matches become `[REDACTED:<rule>]` and the share goes ahead; the Share
sheet lists them (masked context only).

| Rule | Shape |
|---|---|
| `private-key` | `-----BEGIN … PRIVATE KEY-----` blocks |
| `aws-access-key` | `AKIA…` / `ASIA…` |
| `github-token` | `ghp_ gho_ ghu_ ghs_ ghr_ github_pat_` |
| `anthropic-key`, `openai-key` | `sk-ant-…`, `sk-…`, `sk-proj-…` |
| `slack-token`, `stripe-key`, `google-api-key`, `jwt` | `xox?-…`, `sk_live_…`, `AIza…`, `eyJ….….…` |
| `url-credentials` | `scheme://user:pass@` — only `user:pass` |
| `env-assignment` | `…SECRET/TOKEN/PASSWORD/API_KEY…=value` — only the value |
| `known-env-value` | values ≥ 12 chars of the sender's sensitive-named environment variables |

Then paths: the sender's worktree becomes `<worktree>` (rewritten to the
recipient's worktree on take-over) and home becomes `<home>` (never expanded,
so an imported transcript cannot address the recipient's home). Both the plain
and the JSON-escaped (`\/Users\/…`) spellings are replaced.

Pattern-based: a secret with no recognisable shape and no matching environment
variable passes. Images are not scanned.

## Compaction (`readForResume`)

Sharing and handoff read `read_for_resume` (Swift: `readForResume`) instead
of the full transcript, so the destination inherits what the source agent itself would
resume from, not the context it already had to shed. The companion keeps
reading everything.

- **Claude** — last `system`/`compact_boundary` record. Its
  `compactMetadata.preservedSegment` names the summary (`anchorUuid`, a `user`
  record after the boundary) and a verbatim span `headUuid…tailUuid` that sits
  *before* the boundary. Resume order: summary, span, everything after.
- **Codex** — last `compacted` record. On Codex 0.164 the summary is a
  `compaction` item with only `encrypted_content`: it cannot travel. The plain
  text is `retained_context.user_messages` / `assistant_messages`, ordered by
  `order`, then everything after. Older rollouts carry a plain `message`
  summary instead. Developer-role items are harness instructions and skipped.
- **Others** — unchanged (no compaction markers observed).

Summaries are emitted as `userMessage`, never `systemNote`: Claude's writer
turns notes into `system/local_command` records its model never sees (measured
2026-11-06 — a summary sent as a note was forgotten). This also fixed
same-machine handoff of compacted sessions.

Measured on real transcripts (2026-11-07): a Claude session with two
compactions went from 635 to 96 entries, a compacted Codex rollout from 104 to
21.

## Pull request comment

When the branch has a PR and the box is ticked, one comment per share:

```markdown
<!-- flotilla:share ref=refs/flotilla/shares/alice/fix-terminal-margins-8f3a91c2 -->
🛟 **Flotilla session shared** by @alice · Claude Code · 23 prompts · updated 2026-11-07T14:02:11 UTC

`refs/flotilla/shares/alice/fix-terminal-margins-8f3a91c2`

Open in Flotilla → *Import Shared Session…* to read it or take it over.
```

No transcript text, prompts or paths. Re-share edits it in place (a 404 falls
back to creating one); unticking on re-share or Unshare deletes it. A failed
comment after a successful push still counts as shared, with a warning.

## Take-over targets

Every agent with a transcript writer except **Cursor**: its writer seeds the
store by running `agent --print --trust --force`, a real model call with every
check off, fed someone else's transcript. Cursor can still be the *source*.
The picker also hides agents not enabled in Settings, unless that would leave
none.

## Limits

- **Git LFS** works when both sides have git-lfs set up for the repo; Share
  refuses with a message when the repo uses LFS and `git lfs` is missing.
  All git calls run with Homebrew/`~/.local/bin` on `PATH` (see below).
- **Submodules**: only the gitlink travels; Share warns about modified ones.
- **Agent-managed worktrees**: until the agent reports its worktree,
  `workingDirectory` is the project root, so a share in that window snapshots
  the main checkout.
- **Notification**: none — the recipient finds shares in the import list or
  the PR comment.
- **Stale shares** stay on `origin` until unshared.
- Remote is always `origin`; sharing needs a signed-in `gh` for the login.

### `PATH` and git hooks

A push runs the user's hooks. A Git LFS `pre-push` hook (often installed
globally via a hooks template) calls `git-lfs`, which a Finder-launched app's
`PATH` lacks; every push then failed with "git-lfs was not found on your
path". The core's git runner augments `PATH` the same way agent launches
do. This was found by `SessionSharingTests` and also fixed `GitServiceRealRepoTests`'
push tests on machines with such a hook.

## Verification

| Layer | What | Run |
|---|---|---|
| `flotilla-core` (Rust) | package round-trip, every redaction rule incl. false positives, compaction slicing for both agents, sender untouched byte-for-byte, recipient gets exact state, rollback, store JSON, list → read → take over on temp repos | `cd core && cargo test -p flotilla-core` |
| Interop fixtures | `fixtures/share/` was written by the Swift implementation; the Rust output must match it byte for byte | same (`share::interop_tests`) |
| Linux headless | Open Shared Session by URL on a bare origin, list, view, search | `Scripts/test-rune-headless.py` (`test_shared_sessions`) |
| `SessionSharingTests` (app) | full pipeline with real git + Claude codec + scripted `gh`: no secret or sender path on the remote, take-over into Codex, comment edited in place, persistence, failed take-over cleanup | `make test` |
| `SessionSharingLiveTests` (opt-in) | real GitHub repo, real `gh`, real Claude session shared, read, taken over into Claude **and** Codex and resumed for real, comment verified via API, unshare → 404 | see below |
| `SharingScreenshotTests` (opt-in) | documentation captures of every sheet and window from the real store | see below |

Live run (pushes to the repo, opens and closes a PR, a few cents of model calls):

```sh
TEST_RUNNER_FLOTILLA_LIVE_SHARING_REPO=https://github.com/<you>/<private-repo>.git \
TEST_RUNNER_FLOTILLA_LIVE_EVIDENCE_DIR=$PWD/evidence \
xcodebuild -project Flotilla.xcodeproj -scheme Flotilla -configuration Debug \
  -destination 'platform=macOS' -derivedDataPath build/DerivedData \
  test -only-testing:FlotillaUnitTests/SessionSharingLiveTests
```

Captures:

```sh
TEST_RUNNER_FLOTILLA_SHARING_SCREENSHOTS_DIR=$PWD/shots xcodebuild … \
  test -only-testing:FlotillaUnitTests/SharingScreenshotTests
```

Result of the 2026-11-07 live run (private repo, Claude Code + Codex 0.164):
the GitHub token typed into the conversation was masked
(`["github-token"]`), the transcript on GitHub contained neither the token nor
the sender's path, the sender's `git status` was unchanged, the recipient's
worktree showed `M E2E-….md | ?? WIP-….txt`, and both resumed agents recalled
the codeword from the other person's session — Claude: "The codeword is
AURORA-9867, and the database we chose is Postgres."; Codex: "AURORA-9867;
Postgres." Re-share kept comment 6710434039; unshare removed the ref and the
comment returned 404.

## Code map

| Area | Files |
|---|---|
| Format, redaction | `core/flotilla-core/src/share/package.rs`, `share/redact.rs` |
| Service | `core/flotilla-core/src/share/service.rs` — prepare, publish, unshare, list, read, take over |
| Compaction | `read_for_resume` in `core/flotilla-core/src/transcript/claude.rs` and `codex.rs` |
| Git, GitHub | `core/flotilla-core/src/git/share.rs`; sharing calls in `ci/gh.rs` |
| Model | `CoreSessionRecord.share` / `shared_from` / `share_prompt_dismissed_pr`, `CoreProjectRecord.is_collaborative`; migrations `v19_sessionSharing`, `v20_collaborativeProjects` in `store/migrations.rs` |
| Mac | `Packages/FlotillaCore/Sources/FlotillaCore/ShareBridge.swift`; `Flotilla/Services/Sharing/` wraps the core service; `AppStore` — `prepareShare`, `publishShare`, `unshareSession`, `importSharedSession`; UI in `Flotilla/Features/Sharing/`, rendering in `Packages/TranscriptUI` |
| Linux | `core/flotilla-rune-mvp/src/ui/share.rs` — Share sheet, Shared Sessions list, Take Over, read-only viewer, badges, PR prompt; `Request::SaveShare` / `SetCollaborative` / `StartShared` in `api/mod.rs` |
