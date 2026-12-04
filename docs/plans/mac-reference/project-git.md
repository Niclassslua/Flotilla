# Project Git checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `parity-git` at `1726 × 820`. [ProjectGitView](../../../Flotilla/Features/Projects/ProjectGitView.swift) · [ProjectGraphView](../../../Flotilla/Features/Projects/ProjectGraphView.swift) · [DiffPanelView](../../../Flotilla/Features/Diff/DiffPanelView.swift)

## Controls and order

1. **Sub-tab bar (`ProjectGitView`):**
   - `ProjectGit.ScopePicker` (main repo vs active worktree selector, persisted per project in `WorkspaceNavigator.projectGitScopes`).
   - `Divider` (`16 pt`).
   - `ProjectGit.SubTab-Changes` and `ProjectGit.SubTab-Commits` (opens on `Commits` on first visit; persisted per project).
2. **Commits sub-tab (`ProjectGraphView`):**
   - Search & refresh bar: `ProjectGraph.SearchField`, `ProjectGraph.RefreshButton`.
   - DAG commit list: `ProjectGraph.List`, rows `ProjectGraph.Row-<shortSHA>`, `ProjectGraph.Summary`.
   - Detail inspector (`ProjectHistory.Detail`): `ProjectHistory.CopySHAButton`, `ProjectHistory.ExplainButton`, `ProjectHistory.ReleaseNoteButton`, changed files `ProjectHistory.File-<path>`.
3. **Changes sub-tab (`DiffPanelView`):**
   - Header actions: `DiffPanel.PushButton`, `DiffPanel.CreatePullRequestButton`, `DiffPanel.RefreshButton`.
   - File list (`DiffPanel.List`): `DiffPanel.Section-<name>`, `DiffPanel.File-<path>` (with inline diff & per-file discard).
   - Commit composer: `DiffPanel.CommitMessageField`, `DiffPanel.CommitButton`.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Press `ProjectToolRail.Git` (or `⇧⌘G`) with project context. | Opens `ProjectGitView` on `Commits` (`ProjectGit.SubTab-Commits`). Lists `30e7fa5` and `74e611d` with `ProjectHistory.Detail`. | `ProjectGit.ScopePicker`, `ProjectGit.SubTab-Commits`, `ProjectGraph.List`, `ProjectHistory.Detail` | `project-git` |
| Switch to `ProjectGit.SubTab-Changes`. | Shows `DiffPanel.List` with `README.md` under `DiffPanel.Section-Changes`, `DiffPanel.CommitMessageField`, `DiffPanel.CommitButton`. | `ProjectGit.SubTab-Changes`, `DiffPanel.List`, `DiffPanel.File-README.md`, `DiffPanel.CommitButton` | `project-git-changes` |
| Switch `ProjectGit.ScopePicker` to a worktree. | Reloads `Commits` and `Changes` scoped to that worktree's path and preserves the scope per project. | `ProjectGit.ScopePicker` | `project-git` |

## States & Shortcuts

- **Empty / No changes:** `DiffPanel.Empty` when working tree is clean.
- **Shortcuts:** `⇧⌘G` opens Project Git when a project is in context.

## Verification

Captured on `parity-git`: [Commits PNG](captures/parity-git.project-git-commits.dark.1726x820@1x.mac.png) · [Commits AX](captures/parity-git.project-git-commits.dark.1726x820@1x.mac.ax.json) · [Changes PNG](captures/parity-git.project-git-changes.dark.1726x820@1x.mac.png) · [Changes AX](captures/parity-git.project-git-changes.dark.1726x820@1x.mac.ax.json).
