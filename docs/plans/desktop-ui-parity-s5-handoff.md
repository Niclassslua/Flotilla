# S5 Checks and CI handoff for S0

The portable CI service lives in `core/flotilla-core/src/ci/`. Rune owns the fleet poller, Checks drawer, and session badge in `core/flotilla-rune-mvp/src/ui/inspector_checks.rs`.

Apply [the S5 wiring patch](desktop-ui-parity-s5-checks-patch.diff) after [the S4 wiring patch](desktop-ui-parity-s4-branches-log-patch.diff). When composing the slices, keep the S2/S3 fields, requests, and module declarations alongside S5's additions in `main.rs`, `api/mod.rs`, and `ui/mod.rs`. S5 enables the `Tab::Checks` branch in the S4 tab switcher. The focus header's CI badge also opens that tab directly.

- **S3 attention** — The Rune tick replaces `AppState::ci_needs_you` with the IDs whose CI snapshot has an actionable blocking failure. Dismissing its SHA or successfully sending a fix removes the session's CI attention. A later failing SHA can enter Needs You again. Existing waiting or crashed status can still keep the session there.
- **S8 settings** — Read `git.showCIBeforeSessionCommits` from the Rune profile's `settings.json` on startup. If S8 centralizes settings loading, pass that value through the same session service configuration.
- **Delivery** — `Request::DeliverCiFix` maps to the existing core `DeliverMessage` command, which validates the live tmux pane for the requested session. The Fix button is the only sender. The UI shows delivery errors and marks an attempt active after the command succeeds. Prompts carry failed-check names and links, plus any excerpts already opened in the drawer.
- **Fixture runs** — Launch Rune with `--fixture ci-pending`, `ci-passing`, `ci-failing`, or `ci-stale`. Each uses an isolated fixture worktree session. Open Checks from its session badge or from the Git drawer. Widget keys are `git-tab-checks`, `inspector-checks`, `checks-verdict`, `checks-refresh`, `checks-fix`, `checks-dismiss`, `checks-fixing`, `checks-row-0`, `checks-excerpt-0`, and `checks-older-commit`. The two session badge keys are `session-ci-<ID>` and `navigator-ci-<ID>`.

## Verification

A temporary checkout with the S3, S4, and S5 wiring passed 21 Rune tests and seven CI core tests. The four headless fixture runs showed matching verdicts in the drawer and session UI. The failing fixture entered the Board's Needs You view and left it after Dismiss. An isolated worktree with a fake GitHub CLI and a live tmux test pane received zero prompts while polling and one prompt after clicking Fix.
