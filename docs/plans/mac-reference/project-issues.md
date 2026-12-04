# Project Issues checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `parity-git` at `1726 × 820`. [ProjectIssuesView](../../../Flotilla/Features/Projects/Issues/ProjectIssuesView.swift) · [ProjectIssuesViewModel](../../../Flotilla/Features/Projects/Issues/ProjectIssuesViewModel.swift) · [GhService](../../../Packages/GitKit/Sources/GitKit/GhService.swift)

## Controls and order

`HSplitView` (`minWidth: 340, ideal: 460` list | `minWidth: inspectorMin, ideal: 600` detail):
1. **List controls:** `ProjectIssues.Search` ("Search open issues", 300 ms debounce) + Refresh button (`arrow.clockwise`, disabled while loading) + `ProjectIssues.Filter` segmented picker (`All`, `Unassigned` / `With Sessions`).
2. **Issue list:** Rows showing `#number`, title, labels, and linked sessions (with `CIStatusGlyph`).
3. **Detail pane (when an issue is selected):** Issue header (`#number`, title, author, labels, open in browser link), rendered Markdown body, linked sessions list (click to `openSession`), and `Start Session` button (launches `WorkspaceSheet.createSession(issueNumber:)`).

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Press `ProjectToolRail.Issues` (or `⇧⌘U`) on `parity-git` (no GitHub remote). | Shows error/unavailable state (`Couldn't Load Issues` or `GitHub CLI Not Found` when `gh` is absent) without crashing. | `ProjectIssues.Search`, `ProjectIssues.Filter` | `project-issues` |
| With `gh` and a GitHub repo, select an issue and click `Start Session`. | Loads issue body, shows linked sessions (`Session.linkedIssue == issue.number`), and opens New Session pre-linked to the issue. | `ProjectIssuesView`, `WorkspaceSheet.createSession` | `project-issues` |

## `flotilla-core` Service Contract (`GhService.openIssues`)

- `open_issues(repo_path, query) -> Result<Vec<GhIssueSummary>, GhError>` (runs `gh issue list --state open --json number,title,labels,author,updatedAt,url`).
- `issue_detail(repo_path, number) -> Result<GhIssueDetail, GhError>` (runs `gh issue view <number> --json body,comments,...`).
- Graceful unavailable states for missing `gh` binary, unauthenticated `gh`, or non-GitHub repository.

## Verification

Captured on `parity-git`: [Issues PNG](captures/parity-git.issues.dark.1726x820@1x.mac.png) · [Issues AX](captures/parity-git.issues.dark.1726x820@1x.mac.ax.json).
