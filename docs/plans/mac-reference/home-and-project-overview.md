# Home & Project Overview checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `empty`, `mixed-statuses` (`1280 × 820`), and `parity-git` (`1726 × 820`). [HomeDashboardView](../../../Flotilla/Features/Home/HomeDashboardView.swift) · [HomeProjectCard](../../../Flotilla/Features/Home/HomeProjectCard.swift) · [StreamProjectWorkspace](../../../Flotilla/Features/Projects/Workspaces/StreamProjectWorkspace.swift) · [ProjectOverviewViewModel](../../../Flotilla/Features/Projects/Workspaces/ProjectOverviewViewModel.swift)

## Controls and order

### Home (`HomeDashboard`)
1. **Greeting (`Home.Greeting`):** Date (`weekday, month day`) + time-of-day greeting (`Good morning/afternoon/evening/Working late, <Name>`).
2. **Projects section (`Home.RecentProjects`):** Header + `Projects.ImportButton` → grid of `HomeProjectCard` (`ProjectRow-<project.name>`), sorted by most recent session `lastActiveAt`. Each card shows project mark, name, branch, uncommitted/unpushed/worktree summary, and session count.
3. **Widget grid (`Home.Widgets.Grid`, hidden when 0 projects):** `Home.Widgets.EditButton` (`Home.Widgets.DoneButton`, `Home.Widgets.AddButton`, `Home.Widgets.ResetButton` in edit mode) + configured widgets (`Home.Widget-<kind>`, e.g. `contributions`, `weeklyRhythm`, `agentShare`, `busiestHours`, `codebaseGrowth`, `needsYou`, `reviewQueue`).

### Project Overview (`ProjectOverview`, `StreamProjectWorkspace`)
1. **Main column (max reading width `820 pt`):**
   - **Masthead:** Project icon button (opens `ProjectIconPickerSheet`), project name, monospace instrument row (branch, sessions this week, commits).
   - **Activity spine (`feed`):** Chronological timeline interleaving sessions (with last terminal line) and recent commits on a vertical hairline spine.
2. **Context rail (trailing `projectContextWidth`):**
   - **Commit week chart:** 7-day bars (`Project.CommitWeekChart.Day-6` … `Day-0`).
   - **Worktrees section (`ProjectWorktreesSection`):** Active worktrees (`Project.WorktreeRow-<branch>`, up to 12 previewed + show-all toggle).

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `empty` (after onboarding skip). | Shows `Home.Greeting`, `Projects.ImportButton`, empty projects prompt, and hides `Home.Widgets.Grid`. | `HomeDashboard`, `Home.Greeting`, `Projects.ImportButton` | `home-dashboard` |
| Open `mixed-statuses` → `Sidebar.Overview`. | Shows `Home.RecentProjects` with `ProjectRow-Flotilla` and populated `Home.Widgets.Grid`. | `Home.RecentProjects`, `ProjectRow-<name>`, `Home.Widgets.Grid` | `home-dashboard` |
| Click `ProjectRow-Flotilla` (or `Project.ReturnToOverview` from a project tool). | Navigates to `ProjectOverview` for that project. `Toolbar.Back` returns to Home. | `ProjectOverview`, `ProjectWorktreesSection`, `Project.CommitWeekChart.Day-0` | `project-overview` |

## `flotilla-core` Service Contracts (`HomeInsights` & `ProjectOverviewViewModel`)

- **`HomeInsights`:** Aggregates per-project git repo state (`currentBranch`, `dirtyFileCount`, `aheadCount`, `worktreeCount`) and fleet-wide activity stats (`contributions`, `weeklyRhythm`, `agentShare`, `busiestHours`, `codebaseGrowth`) from local git logs and session DB.
- **`ProjectOverviewViewModel`:** Loads `worktrees`, `snapshots` (dirty/ahead/behind per worktree), `recentCommits`, and `pulse` (7-day commit counts) for `project.rootPath`, interleaving them with `project.sessions` into `timelineElements`.

## Verification

Captured on `mixed-statuses` and `parity-git`: [Home PNG](captures/mixed-statuses.home.dark.1280x820@1x.mac.png) · [Home AX](captures/mixed-statuses.home.dark.1280x820@1x.mac.ax.json) · [Project Overview PNG](captures/parity-git.project-overview.dark.1726x820@1x.mac.png) · [Project Overview AX](captures/parity-git.project-overview.dark.1726x820@1x.mac.ax.json).
