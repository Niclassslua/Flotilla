# Checks & CI checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `parity-git` at `1726 × 820`. [Checks views](../../../Flotilla/Features/Session/SessionChecksViews.swift) · [CIStatusStore](../../../Flotilla/Services/CIStatusStore.swift) · [GhService](../../../Packages/GitKit/Sources/GitKit/GhService.swift)

## Controls and order

Inside `GitSidebar.Tab.Checks`:
1. **Verdict header (`GitSidebar.Checks.Verdict`):** `CIVerdict` icon + title (`Failing`, `Running`, `Checks passing`, `Ready to merge`, `Not pushed`, `No checks`, etc.) + `GitSidebar.Checks.Refresh` button.
2. **Action bar (when failing & actionable):**
   - `GitSidebar.Checks.Fix` — user-initiated button that delivers a fix prompt to the session's PTY (**never auto-fires**).
   - `GitSidebar.Checks.Dismiss` — dismisses the failure for the current commit SHA (clears it from Needs You).
   - `GitSidebar.Checks.Fixing` — shown while a fix attempt is in flight (`CIFixAttempt`).
3. **Check list (`GitSidebar.Checks.List`):**
   - Per-check row (`GitSidebar.Checks.Row`): `CICheckState` glyph (`passing`, `failing`, `pending`, `skipped`), check name, duration/conclusion, and expandable failure log excerpt (`GitSidebar.Checks.Excerpt`).
   - Settled/stale indicator (`GitSidebar.Checks.Settled`) when showing results from an older commit (`isForOlderCommit`) or stale poll (`CIPollProblem`).

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `GitSidebar.Tab.Checks` on `parity-git` (local repo without GitHub remote). | Shows unavailable/problem state (`notGitHub` / `No checks`) without crashing, and offers `GitSidebar.Checks.Refresh`. | `GitSidebar.Tab.Checks`, `GitSidebar.Checks.Refresh` | `inspector-checks` |
| Render `pending`, `passing`, `failing`, and `stale` (`isForOlderCommit`) CI snapshots. | Verdict matches across `GitSidebar.Checks.Verdict`, session list `CIStatusGlyph`, and `FleetAttention.needsYouSessionIDs`. | `GitSidebar.Checks.Verdict`, `GitSidebar.Checks.List`, `GitSidebar.Checks.Row` | `inspector-checks` |
| Click `GitSidebar.Checks.Fix` on a failing check. | Sends fix prompt to the target session's PTY (`deliver(prompt, sessionID)`) and shows `GitSidebar.Checks.Fixing`. Never triggers automatically on poll. | `GitSidebar.Checks.Fix`, `GitSidebar.Checks.Fixing` | `inspector-checks` |
| Click `GitSidebar.Checks.Dismiss`. | Records `(sessionID, commitSHA)` as dismissed; removes session from `needsYouSessionIDs` until a new commit SHA arrives. | `GitSidebar.Checks.Dismiss` | `inspector-checks` |

## `flotilla-core` Service Contract (`GhService` / `CIStatusStore`)

Mac currently implements CI polling in Swift (`Packages/GitKit/Sources/GitKit/GhService.swift` + `Flotilla/Services/CIStatusStore.swift`). `core/flotilla-core` needs:
- **Subprocess wrapper (`gh`):**
  - `ci_status(repo_path, branch) -> Result<CIStatus, CIPollProblem>` (runs `gh pr view` / `gh run list` / `gh api` for check runs + PR merge/review state).
  - `check_log_excerpt(repo_path, run_id) -> Result<String, Error>` (lazy-loaded on row expand).
- **Polling & State Machine:**
  - Intervals: `30s` while `pending` or within `120s` of a local tip change (`awaitingCIWindow`); `180s` once settled; `600s` backoff on `CIPollProblem` (`signedOut`, `notGitHub`, `offline`, `other`).
  - Local git tip probe every `20s` (`rev-parse HEAD`) to detect pushes without spawning `gh`.
  - Pre-session commit suppression: hide CI for commits predating the worktree's first commit unless a PR exists or `showsCIBeforeSessionCommits` is enabled.
  - Attention output: `needs_you_session_ids` = sessions with `status.isActionable && !status.blockingFailures.isEmpty && !isDismissed(session, commitSHA)`.

## Verification

Captured on `parity-git`: [Checks PNG](captures/parity-git.checks.dark.1726x820@1x.mac.png) · [Checks AX](captures/parity-git.checks.dark.1726x820@1x.mac.ax.json).
