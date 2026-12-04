# Session Review checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. [SessionReviewWindow](../../../Flotilla/Features/Review/SessionReviewWindow.swift) · [SessionReviewViewModel](../../../Flotilla/Features/Review/SessionReviewViewModel.swift)

## Controls and order

Dedicated window (`SessionReviewWindow.sceneID = "session-review"`, min `1000 × 560 pt`), opened via `SessionBar.Review.<title>` or `⇧⌘R` (enabled only when `session.status == .readyForReview`):
1. **Header bar (`ReviewHeaderBar`):**
   - Branch chip + `Review.Scope.Branch` / `Review.Scope.Uncommitted`
   - `Review.Mode.SideBySide` / `Review.Mode.Inline`
   - `Review.Display.AllFiles` / `Review.Display.SingleFile`
   - `Review.WrapLines`
   - `Review.Refresh` + `Review.Send` (opens `Review.SendSheet`)
2. **Banners:**
   - `ReviewWindow.CIVerdict` (when `ciStatusStore.snapshot(for:).verdict.isWorthAChip`, with "Show Checks" button)
   - `Review.StaleBanner` (if session leaves `.readyForReview` while window is open — never auto-reloads)
3. **Body (`HStack`):**
   - `Review.FileList`: `Review.FileRow-<path>` + `Review.FileViewed-<path>` tick.
   - `Review.DiffPane`: `Review.FileSection-<path>`, `Review.CommentOnFile-<path>`, hunks (`Review.Hunk.Inline` / `Review.Hunk.SideBySide`), lines (`Review.DiffLine-<path>-<side>-<line>`), inline comment editor (`Review.CommentEditor`, `Review.CommentSubmit`, `Review.CommentCancel`).
4. **Send sheet (`Review.SendSheet`):**
   - Destination rows (`Review.SendDestination-<label>` — original session, other live sessions, or launch new agent) that deliver the compiled review comment prompt to the target session's PTY.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Select a `readyForReview` session and press `SessionBar.Review.<title>` (or `⇧⌘R`). | Opens `Review.Window` with `Review.FileList` and `Review.DiffPane`. `⇧⌘R` is disabled for non-`readyForReview` sessions. | `SessionBar.Review.<title>`, `Review.Window`, `Review.FileList`, `Review.DiffPane` | `review-window` |
| Toggle `Review.Mode.SideBySide` ↔ `Review.Mode.Inline` and `Review.Scope.Branch` ↔ `Review.Scope.Uncommitted`. | Diff hunks switch between `Review.Hunk.SideBySide` and `Review.Hunk.Inline`; file list updates for scope. | `Review.Mode.SideBySide`, `Review.Mode.Inline`, `Review.Scope.Branch`, `Review.Scope.Uncommitted` | `review-window` |
| Add a comment via `Review.CommentOnFile-<path>` → `Review.CommentSubmit`, then open `Review.Send` and pick `Review.SendDestination-<label>`. | Comment persists; sending delivers the formatted review prompt to the chosen session's PTY. | `Review.CommentEditor`, `Review.Send`, `Review.SendSheet`, `Review.SendDestination-<label>` | `review-send` |

## `flotilla-core` Service Contract

- **Diff & Comments:** `review_diff(repo_path, scope: Branch | Uncommitted) -> Result<ReviewDiff, GitError>`; review comments stored in SQLite (`SessionRepository` / `ReviewComment`) keyed by `(session_id, path, side, line)`.
- **Prompt Delivery:** `deliver_review_comments(target_session_id, prompt) -> Result<(), ProcessError>` writes the compiled comment prompt to the target session's PTY (and optionally launches a new session if requested).

## Verification

Source-verified against `SessionReviewWindow.swift` and `AXID.swift`. Session bar state captured on `mixed-statuses`: [Review Session Bar PNG](captures/mixed-statuses.review.dark.1280x820@1x.mac.png) · [Review Session Bar AX](captures/mixed-statuses.review.dark.1280x820@1x.mac.ax.json).
