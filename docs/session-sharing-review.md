# Session sharing — code review (2026-11-11)

Review of branch `Multiplayer` at `75e6cf5` (11 commits, +6.7k lines) against
its merge base with `main`. The whole diff was read and the redaction patterns
were run standalone against realistic input. The app was not built and the
test suites were not run.

**Verdict:** the git plumbing is good, but the secret redaction is not fit to
ship, and that is the one part where a mistake is permanent.

## Problems

### 1. The redactor misses the common cases, and the UI says "None found"

The branch's patterns, run standalone:

| Input | Result |
|---|---|
| `DB_PASSWORD=…` on its own line (control) | hit |
| `.env` read through the agent's Read tool (`     1\tDB_PASSWORD=…`) | miss |
| `password: …` in lowercase | miss |
| `"API_KEY": "…"` or `"apiKey": "…"` in JSON | miss |
| `Authorization: Bearer …` | miss |
| `docker run -e DB_PASSWORD=…`, `FOO=1 DB_PASSWORD=… npm start` | miss |
| `DB_PASSWORD=…` at a line start inside a tool input | miss |
| AWS key or GitHub token at a line start inside a tool input | miss |

- `env-assignment` only matches at line start (`(?m)^[ \t]*`) and is
  case-sensitive. A line-number prefix, a quote, or any preceding word
  defeats it.
- Tool inputs are scanned as raw JSON text (`CanonicalEntry.mapStrings`), so a
  newline is the two characters `\n`. The `n` is a word character, which kills
  the `\b` anchor on every shaped rule, and `^` never matches.
- The doc comment in `SecretRedactor.swift` cites
  `curl -H "Authorization: …"` as motivation; no rule covers it.
- `SharePackageTests` only feed bare strings, so they pass.
- The Share sheet shows "Secrets: None found" with a green shield.

### 2. `known-env-value` is close to dead in production

`AppStore` builds `SessionShareService` with the default environment, which is
the app's own process environment. A Finder-launched app doesn't have the
shell's secrets — the branch's own `PATH` fix exists for the same reason.

### 3. The code snapshot is neither redacted nor reviewable

`git add -A` in the private index pushes every untracked, non-ignored file.
The sheet shows only a file count: no list, no size cap. The outgoing
transcript can't be read before publishing either, only the snippets around
hits.

### 4. "Unshare deletes it" is not true

The popover in `ShareSessionSheet.swift` says so; `docs/session-sharing.md`
says "treat a share as published". Deleting a session leaves the ref on
`origin` forever, and there is no expiry or cleanup.

### 5. Sender identity is self-asserted

The "from @login" badge, the "mine" marker and the handoff note injected into
the agent's context all come from the manifest. Anyone with push access can be
anyone.

### 6. One of the three audiences isn't served

Hard-wired to `origin` and needs push access, so fork contributors can't share
to upstream.

### 7. The branch doesn't merge

Five conflicts with `main`: `project.pbxproj`, `SessionCard.swift`, companion
`TranscriptRows.swift`, `TranscriptSearch.swift` (deleted here, modified on
main) and `TranscriptLayout.swift`. The "questions card" commit exists on both
sides with different content. Two unrelated fixes (`b0520e9`, `7149229`) are
bundled in and should land on their own.

### Smaller

- `SecretRuleName.display` uses ids that don't exist (`aws`, `anthropic`,
  `openai`, `slack`, `stripe`, `google`), so six rules show their raw id.
- The transcript is captured when the sheet opens and the code when Share is
  pressed; a working agent yields a mismatched pair.
- With agent-managed worktrees a share can snapshot the main checkout.
  Documented, but nothing stops it.
- Listing shares fetches every teammate's full snapshot into the local repo.
- The take-over branch name comes from the untrusted manifest, and a directory
  is created from it before git validates it; `../` creates stray folders.
- The session title goes unredacted into the ref name and commit message.
- `git fetch <typed remote>` has no `--` separator.
- `docs/session-sharing.md` still describes a PR "box" where the UI has a
  picker.

## What's good

- **Snapshot design.** Private index, `commit-tree` on top of `HEAD`, never
  touches the sender's index, branch or stash, with tests asserting that byte
  for byte. Take-over via `reset --mixed HEAD~1` is the right trick.
- **No server.** Hidden refs as transport is the laziest thing that works.
- **Reuse.** Built on handoff transcoding; extracting `TranscriptUI` removed
  about 250 lines from the companion.
- **Compaction-aware resume**, which fixed a real same-machine handoff bug.
- **Threat instincts.** Cursor excluded as a take-over target, `<home>` never
  expanded, the PR comment carries no content.
- **Robustness.** Rollback on every take-over failure path; format versioning.

## Before merging

1. Fix the redactor: decode tool-input JSON before scanning, make the
   assignment rule case-insensitive and not line-anchored, add a Bearer rule,
   test with real tool-shaped fixtures.
2. Replace "None found" with wording that doesn't promise safety; add a way to
   read the outgoing transcript and file list.
3. Fix the "Unshare deletes it" copy.
4. Rebase onto `main` and split out the two unrelated fixes.
