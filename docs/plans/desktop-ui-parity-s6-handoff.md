# S6 Home and Project Overview handoff

The feature modules are `ui/home.rs` and `ui/project_overview.rs`. Apply [the S6 wiring patch](desktop-ui-parity-s6-home-overview-patch.diff) from the repository root after including both modules.

- The shell renders Home and Project Overview with the existing Back and Forward history. The overview's session links use the normal Focus route. Project tools can use `project_overview::return_to_overview(project_id)` for their Overview button.
- Project Git links carry `Destination::ProjectGitContext(project_id, context)`. S7b should consume `context.changes` for the Changes tab, `context.worktree` for checkout scope, and `context.commit` for the preselected commit in History. The included shell wiring opens the existing Git placeholder until S7b lands. Keep the contextual destination in history so Forward restores the same commit or worktree.
- Home imports one local project folder by path. The session worker validates and canonicalizes the path, rejects duplicate folders, and persists the project through `Command::SaveProject`. Git data loads from the actual repository and refreshes in the background. Fixture mode uses the fixture's session and worktree data.
- The widget editor supports add, remove, and reset for the five default activity widgets and the two session queues. Preferences live in the Rune profile. Additional Mac widgets, per-widget configuration, the Mac workspace importer, and the project icon editor are outside this implementation.

## Smoke checks

- With the empty fixture, open Home and check the Add Project entry and empty prompt.
- With `mixed-statuses`, open Home via `tool-home`, then activate `home-project-<id>`. Look for `project-overview-feed`, `project-worktrees-section`, and `project-commit-week-day-0`. Use `global-back` to return to Home.
- Add a local repository with a commit. Its project card should appear on Home and survive restart. Open the card and check `project-feed-commit-<sha>`. Use the session feed and linked-worktree session buttons to verify the selected session and Back behavior.
