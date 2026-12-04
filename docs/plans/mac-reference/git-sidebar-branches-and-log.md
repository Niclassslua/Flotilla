# Git sidebar · Branches & Log checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use the disposable `parity-git` repository (`main` + `feature/auth`, 2 commits) at `1726 × 820`. [Sidebar view](../../../Flotilla/Features/Session/SessionGitSidebar.swift) · [View model](../../../Flotilla/Features/Session/SessionGitSidebarViewModel.swift)

## Controls and order

Shared drawer header (`GitSidebar`): `Git` title + current branch + `GitSidebar.Close` → 4-tab bar: `GitSidebar.Tab.Changes`, `GitSidebar.Tab.Branches`, `GitSidebar.Tab.Log`, `GitSidebar.Tab.Checks`.

### Branches tab (`GitSidebar.Tab.Branches`)
1. **New Branch trigger / composer:**
   - Collapsed: `GitSidebar.Branches.New` ("New Branch").
   - Expanded: `GitSidebar.Branches.Name` (text field) + `GitSidebar.Branches.Create` + Cancel.
2. **Branch list (`GitSidebar.Branches.List`):**
   - Rows: `GitSidebar.Branches.Row-<branch>` (e.g., `GitSidebar.Branches.Row-main`, `GitSidebar.Branches.Row-feature/auth`).
   - Current branch badge + ahead/behind counts; context/row actions for checkout, merge, or delete (non-current).
3. **Error banner:** `GitSidebar.ActionError` (dismissible, retains list).

### Log tab (`GitSidebar.Tab.Log`)
1. **Branch filter picker:** `GitSidebar.Log.Branch` (filters commits to selected branch or all branches).
2. **Commit list (`GitSidebar.Log.List`):**
   - Rows: `GitSidebar.Log.Commit-<shortSHA>` (e.g., `GitSidebar.Log.Commit-74e611d`).
   - Selecting a commit loads its commit detail (author, date, message, changed files).

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `GitSidebar.Tab.Branches` on `parity-git`. | Lists `main` (current) and `feature/auth`. `GitSidebar.Branches.New` toggles the branch creation field (`GitSidebar.Branches.Name`, `GitSidebar.Branches.Create`). | `GitSidebar.Branches.List`, `GitSidebar.Branches.Row-<branch>`, `GitSidebar.Branches.New` | `inspector-branches` |
| Create or switch branch in isolated repo, or trigger an error. | Successful checkout/create refreshes branch list and header branch. Failed Git command surfaces `GitSidebar.ActionError` without clearing the list. | `GitSidebar.ActionError` | `inspector-branches` |
| Switch to `GitSidebar.Tab.Log`. | Shows `GitSidebar.Log.Branch` filter and `GitSidebar.Log.List` with `GitSidebar.Log.Commit-<shortSHA>` rows. Selecting a commit loads its detail. | `GitSidebar.Log.Branch`, `GitSidebar.Log.List`, `GitSidebar.Log.Commit-<shortSHA>` | `inspector-log` |
| Switch sessions while a tab is loading. | `SessionGitSidebarViewModel` is cached per working directory; switching sessions updates the drawer's active worktree scope and discards stale in-flight results from the previous worktree. | `WorkspaceNavigator.sessionGitSidebarViewModel` | `inspector` |

## States & Shortcuts

- **Loading / Empty / Error:** Shows progress indicator on initial load (`!hasLoaded`), empty message when no branches/commits match, and `GitSidebar.ActionError` on command failure.
- **Shortcuts:** No dedicated tab shortcuts; `SessionBar.GitSidebarToggle` opens/closes the drawer.
- **Light / System appearance:** Inherits inspector surface (`280–480 pt`, ideal `360 pt`).

## Verification

Captured on `parity-git`: [Branches PNG](captures/parity-git.branches.dark.1726x820@1x.mac.png) · [Branches AX](captures/parity-git.branches.dark.1726x820@1x.mac.ax.json) · [Log PNG](captures/parity-git.log.dark.1726x820@1x.mac.png) · [Log AX](captures/parity-git.log.dark.1726x820@1x.mac.ax.json).
