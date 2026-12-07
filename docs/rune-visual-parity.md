# Rune visual parity with macOS

## Finding

Rune reproduces the main regions of Flotilla. It still feels flatter because the relationships between those regions are weaker. Primary actions often look like utility controls, titles compete with metadata, and the same panel treatment serves as a page section, a list selection, a dialog, and a call to action. Home and Focus show the largest difference even when the window geometry matches.

Use the macOS app with Liquid Glass on as the reference for hierarchy and with it off as a reference for opaque surfaces. Linux can preserve the same hierarchy through tone, borders, typography, and selective elevation. Keep Linux window controls, keyboard conventions, and font rendering native. Preserve Rune’s widget keys and the workflows behind them when changing their presentation.

## Evidence and scope

This audit covers the desktop source and shared dark-mode fixtures available on December 6, 2026. **Capture** means visible in a paired render or an archived comparison. **Source** means the current implementations establish the difference. **Verify** means a matched capture or interaction check is still needed. The five current Rune fixture renders were generated headlessly with Metal on macOS and compared with saved SwiftUI captures. Older native X11 and Wayland captures provide platform context. There is no fresh native Linux walkthrough across all the surfaces below. The automated comparison also lacks live Mac terminal anchors and expects an outdated anchor for empty Home, so it cannot certify visual parity. [Gallery procedure](plans/desktop-ui-parity-gallery.md) · [Mac reference captures](plans/mac-reference/README.md) · [UI vocabulary](ui-vocabulary.md)

The audit follows desktop routes and shared controls, including current differences that would require behavior before they could look the same. macOS system integrations and the iOS app are outside the visual implementation; their desktop entry points are called out where they affect the shell or Settings.

## Shared visual system

| Area | Gap and work |
| --- | --- |
| Surface roles | **Capture.** Rune’s canvas, panels, controls, and overlay surfaces cluster around similar dark tones. Establish a visible progression from inset terminal to canvas, navigation, docked inspector, and floating overlay. Use stronger edge separation where one surface occludes another, and a quiet divider where surfaces are adjacent. |
| Typography | **Capture and source.** Rune maps much of its interface through Inter body, label and caption styles. On Mac, title, provider, numeric metadata, captions, and controls each carry a recognizable weight. Define equivalent roles, then apply them to major headers, titles, short metadata, and descriptions. Compare optical size and weight at 1× and 2×. |
| Accent and semantic color | **Capture.** Mac uses orange for the strongest action and active rail selection, and distinct colors for status. Rune status dots are recognizable, but selection, default actions and focus can read at the same strength. Give each state a role. Audit added/removed text and backgrounds, warning, destructive action, neutral selection, and keyboard focus in Light and Dark. |
| Buttons and toggles | **Source and verify.** Equal-size, similarly filled buttons obscure the difference between default, contextual, destructive, inactive, and selected actions. Compare circular/capsule controls, segmented controls, text buttons, icon-only tools, toggles, and menus in idle, hover, pressed, checked, focus, busy, and disabled states. |
| Iconography and branding | **Capture.** The Rune sailboat plus text lockup, thinner rail glyphs, and small tool icons differ from the Mac wordmark, provider marks and icon weights. Compare shapes for the same action, optical alignment, label spacing, and sizes in compact and regular variants. Preserve platform-standard symbols where they communicate the same action. |
| Borders, radius and elevation | **Capture and source.** Too many Rune sections use a similar rounded frame. Reserve larger rounded and elevated surfaces for cards or overlays. Use shared inner radius for controls, simple seams for docked panes, and a softer inset edge for terminal content. Match modal depth and selected-row contrast at the same viewport. |
| Interaction feedback | **Verify.** Compare pointer hover, tooltip delay and placement, text insertion and selection, drag preview/insertion targets, menu dismissal, focus return and reduced motion. Check that the selected state remains legible while the window is inactive. |
| Responsive content | **Capture and verify.** The saved Mac captures have different minimum sizes for fixture and regular windows. Compare equal *content* sizes first. Check title and branch truncation, long paths, overflow, internal scrolling, pane dividers, safe closing controls, and display scaling separately. |

[Design context](../.impeccable.md) · [Shared tokens](../design/tokens.json) · [Rune theme](../core/flotilla-rune-mvp/src/theme/mod.rs)

## Shell and Navigator

| Surface | Gap and work |
| --- | --- |
| Global bar | **Capture.** The layout is recognizable. The Rune logo reads smaller and its control groups are flatter. Recheck wordmark optical size, horizontal gaps, toolbar/background seam, back/forward pairing, separation of utility and presentation actions, and the active Grid/Board treatment. Keep Awake is disabled in Rune, which affects both appearance and feedback. |
| Tool rail | **Capture.** Mac Home is an accent-colored selection with a clear marker at the edge. Rune selection is quieter. Bring active tool, idle tools, and unavailable tools into distinct states. Check icon-only and labeled layout, first-item spacing, dividing rule after Home, and the tooltip when no project is available. |
| Navigator search and list utilities | **Capture and source.** Search starts in roughly the same position, but the per-project list begins immediately below it on Mac. Rune inserts All Sessions, Needs You, Working, and Ready first, even on an empty fleet in the audit baseline. In the 1280 × 820 long-title pair, the first session row starts at y=275 in Rune versus y=138 on Mac, while each row is 62 points tall. Mac routes smart lists through Workspace. Decide where to keep those shortcuts and remove the visual competition with projects. Compare clear, empty search, no results, resizable Navigator width and expand/collapse-all controls. |
| Project headers | **Capture and source.** Rune uses a small initial badge and count. Mac’s accent, larger project mark, path, disclosure, and separator make the project easier to identify. Work through populated, selected, hovered, collapsed, long-name and General states, then account for custom symbols, accents and images plus their context-menu presentation. |
| Session sidebar row | **Capture.** The provider/branch line and title read closer in weight in Rune. Give the title more weight, group provider and branch as context, and keep status and diagnostics subordinate. Compare status dot and reasons, CI ring/badge, diff stats, age, long titles, multi-select, and distinct Grid membership. |
| List footer and actions | **Capture and verify.** Both pin New Session, but Rune’s low-contrast floating button blends into the list in disabled/fixture states. Compare default, hover, focus and pressed states, scroll clearance under the button, and how the Mac menu/swipe actions and removal confirmation surface relative to Rune’s controls. |
| Banners and empty workspace | **Source and verify.** Mac has a separate startup-warning and operation-error stack and a more developed unselected workspace. Compare missing-tool hints, dismiss control, persistent and transient error placement, and the unselected/session-empty/filtered-empty variants. |
| Session group bar | **Source and verify.** Compare All, each project and General, count placement, selected fill, clipping or scroll with many projects, and how the grid controls align to the other edge. Check that selection reads consistently across Focus, Grid and Board independently of the visible destination in the Navigator. |

[Mac shell and commands](plans/mac-reference/shell-and-commands.md) · [Mac fleet scope and group bar](plans/mac-reference/fleet-scope-and-group-bar.md) · [Rune shell](../core/flotilla-rune-mvp/src/ui/shell.rs) · [Rune Navigator](../core/flotilla-rune-mvp/src/ui/sidebar.rs)

## Home and project workspace

| Surface | Gap and work |
| --- | --- |
| Home canvas | **Capture.** Mac has a restrained warm fade at top, a stronger display heading and a warm date, then settles into the workspace canvas. Rune’s date is muted and its body stays near-black from top to bottom. Match the top-to-content rhythm, greeting weight and tracking, maximum content width and horizontal gutters. |
| Empty Home | **Capture.** Mac uses a large project onboarding surface with a clear Add Project, secondary Import Workspace and a project illustration. Rune has a small header action and slim empty message. Restore the clear primary action, room for short guidance and the visual mass of the Mac card. Workspace import needs its own behavior before offering an actionable control. |
| Projects and cards | **Source.** Rune condenses branch, cleanliness, unpushed work, worktrees, and session count into short text. Mac gives them different roles through marks, chips, change counts, and attention text. Rune caps cards at 290 points while macOS uses 340–420-point adaptive cards. Match card proportions, project identity, hierarchy of branch and stats, overflow, and project action menu. Verify populated, no-Git, loading, clean, dirty, and long-name cards at both narrow and wide layouts. |
| Activity and widgets | **Source.** Rune’s seven widget kinds have fixed ordering. Mac provides thirteen, a gallery, per-widget controls, resize, reorder and richer loading states. Inventory each widget already in Rune for chart labels, scale, cell spacing, status colors, empty and skeleton states. Cover the missing Loose Ends, Agent Screenshots, Streak, Today, Hot Files, and Top Permissions separately. Compare the gallery preview, card handles, drop indicator, range controls, and empty all-widgets-removed state. |
| Add/relocate and project identity | **Source.** Rune opens a path field inline. Mac’s project path, icon picker, cropper, and project actions have their own presentation. Match field hierarchy, validation, error/busy placement, chooser affordance, and selected swatches when those routes exist in Rune. |
| Project masthead | **Archived capture and source.** Rune uses an inset rounded card. Mac uses a full-width header band with project mark, path, and instrument row for branch, drift, diff and commits per week. Restore the masthead/body division and compare wrapping, separators, and alignment with the Navigator. |
| Activity feed | **Source.** Match day labels, timeline spine and dot alignment, compact commit rows versus active-session hero rows, terminal activity snippet, and the earlier-commits footer. Compare selected, waiting, ready, idle, loading, empty and long-history fixtures. |
| Context column | **Archived capture and source.** Rune uses stacked bordered sections, while Mac treats worktrees, working tree and this week as sections of one full-height pane. Compare pane edge, internal separators, branch and churn chips, expanded worktrees, Git links and chart labels. |
| Tool return bar | **Source and verify.** Compare the shared back affordance and `Overview / Project / Tool` breadcrumb, its initial inset, disabled/loading behavior, and whether scroll starts below the bar on each tool. |

[Mac Home and Project Overview](plans/mac-reference/home-and-project-overview.md) · [Rune Home](../core/flotilla-rune-mvp/src/ui/home.rs) · [Rune Project Overview](../core/flotilla-rune-mvp/src/ui/project_overview.rs)

## Focus, live terminal, Grid and Board

| Surface | Gap and work |
| --- | --- |
| Focus Session Bar | **Capture and source.** Rune gives status text, provider, title, branch, worktree and action glyphs similar visual emphasis. Mac leads with a status indicator, provider capsule and defined project/title lockup. Clarify that order, give the title room, then group branch, worktree, elapsed, diff, CI and issue context behind it. Both headers are 34 points high, but the long-title fixture gives the title about 188 points in Rune and 565 points on Mac. Compare inline rename focus, metadata priority and truncation at real narrow widths. |
| Focus actions | **Source.** Rune shows Reattach, Restart, Restart Fresh, Delete, Review, and Changes as similarly weighted glyphs. Compare which Mac actions are immediate, contextual or only available in certain states. Visually separate destructive operations, use distinct glyphs for different restart commands, and give the visible inspector an unmistakable selected state. Audit linked issue, screenshot panel, shortcut hints and per-action tooltips. |
| Terminal rendering | **Capture and verify.** Rune’s terminal reads darker in the saved pairs. Compare live content using the same output, ANSI palette, cursor, selection, font metrics, line and cell spacing, padding, scrollback edge, and focused/unfocused contrast. Check CJK, emoji, bold/italic, scrollback line reflow, resize, mouse reporting and IME preedit visually as well as behaviorally. |
| Terminal recovery | **Capture and source.** A detached fixture reports Agent Exited in Rune while its row says Working. Mac distinguishes clean exit, crash and attachment unavailable, with a centered diagnostic and recovery actions. Match the state model, centered hierarchy, Settings/Restart affordances, and Show Output presentation. Verify loading, missing binary, failures and recovery while inspector is open. |
| Screenshot panel | **Source.** Mac exposes captured agent screenshots as a distinct panel and window. Rune Focus has no equivalent. Cover the trigger, panel, thumbnails, empty state and image opening if the workflow is added. |
| Grid controls and tile bar | **Source and verify.** Match dimensions swatch, Add All, Empty and Dim as a control group. Check status border, provider/title, tile metadata, focus action, selected/dim treatment, and idle/stopped/pending terminal placeholders. Inspect 1×1, multiple live panes, empty cells and narrow tiles. Rune records the measured width but drops measured height in its layout callbacks, so the grid falls back to minimum tile height. Mac distributes the available height. Compare Rune’s click-only dimensions picker and preset dim levels with the Mac hover preview and slider. |
| Grid gestures | **Source.** Rune has keyboard dimension changes and membership controls. Compare Mac drag preview, reorder insertion, pinch and modifier-scroll zoom, plus retained focus when the layout changes. Mac toggles membership on the whole Navigator row and marks it with a perimeter and check. Rune navigates on row click and uses a separate footer button. Capture both membership and reordered states. |
| Board columns | **Source and verify.** Compare header hierarchy, status/placeholders, counts, card gutters, lane/background separation, horizontal overflow, add-column affordance and menus. Check empty lanes, dense lanes, busy lanes and custom lane configuration. |
| Board cards and drop states | **Source.** Compare title, provider, status, diff/churn, CI glyph, last output, and card actions before adding more surface styling. Mac drag reorders within the column and shows an insertion slot. Rune drag attempts a cross-column status transition and highlights the whole lane. Match the intent before styling the drag preview. Compare Rune’s flat card fill and status border with Mac’s tinted heading and metadata. |

[Mac Focus](plans/mac-reference/focus.md) · [Mac Grid](plans/mac-reference/grid.md) · [Mac Board and Needs You](plans/mac-reference/board-and-needs-you.md) · [Rune Focus](../core/flotilla-rune-mvp/src/ui/session.rs) · [Rune Grid](../core/flotilla-rune-mvp/src/ui/grid.rs) · [Rune Board](../core/flotilla-rune-mvp/src/ui/board.rs)

## Session Git sidebar and Review

| Surface | Gap and work |
| --- | --- |
| Inspector chassis | **Archived capture.** Mac tabs pair glyphs and labels and give the selected tab stronger emphasis. Rune’s tabs and controls read flatter. Compare the tab strip, width, divider, resize hit target, header padding, scroll boundaries and empty footer across Changes, Branches, Log and Checks. |
| Changes | **Archived capture and source.** Match the Uncommitted/branch comparison control, stats, staged and unstaged headers, gutter/row icons, disclosure, path hierarchy, and add/remove colors. Mac gives Commit a stronger accent and has per-file discard confirmation. Audit loading, no changes, expanded patches, untracked and binary changes, staged state, commit composing, and operation errors. |
| Branches | **Source and verify.** Compare current/other, local/remote, checked-out elsewhere and ahead/behind treatments. Match branch-row indentation, diagnostic/chip positions, hover actions and menu/confirmation presentation. |
| Log | **Source and verify.** Match branch filtering, commit row subject/author/time/SHA roles, selected detail, ref chips, touched-file rows and hunk header, plus pending/empty/error and keyboard navigation. |
| Checks | **Source.** Mac visually leads with a verdict and action, then expands failures and excerpts. Compare badge on the tab, notice tones, CI progress counts and rings, stale result styling, Fix/Dismiss, and logs. Mac has an editable prompt preview before sending; Rune’s direct action lacks the equivalent. |
| Review window and controls | **Source.** Mac opens a dedicated window with a toolbar and split workspace. Rune uses a 1040 × 680 in-app overlay with standalone text buttons. Compare grouped mode/coverage segments, file count, change summary, viewed progress, and Send Review prominence. Rune’s Side by Side and Wrap controls need to drive the renderer before matching their visual states. |
| Review file and diff panes | **Source.** Rune has a flat file list. Mac has a searchable collapsible file tree. Compare viewed ticks, comment counts, selected file, Single/All Files, sticky or repeat file headings, source gutters, line markers, syntax colors, wrap and aligned before/after hunks. Check rename, empty/binary, large diffs, and stale reviewed files. |
| Review comments and send | **Source.** Mac has line-anchored and file-level threads, sent-history cues, preview, and a new-session destination. Rune currently offers a file-level comment and existing live destinations. Match composer, preview, disabled/send feedback, and delivery error treatment after preserving drafts through failures. |

[Mac Changes](plans/mac-reference/changes.md) · [Mac Branches and Log](plans/mac-reference/git-sidebar-branches-and-log.md) · [Mac Checks](plans/mac-reference/checks-and-ci.md) · [Mac Review](plans/mac-reference/review.md) · [Rune inspector](../core/flotilla-rune-mvp/src/ui/inspector.rs) · [Rune Review](../core/flotilla-rune-mvp/src/ui/review.rs)

## Project tools

| Surface | Gap and work |
| --- | --- |
| Project Git Changes | **Source and verify.** Mac gives Changes and Commits full-width icon tabs, in that order. Rune has left-aligned text chips in the opposite order, alongside Scope and Refresh. Match the rail route’s scope picker, Changes/Commits segment, checkout identity, uncommitted comparison, file summaries, diff row typographic hierarchy and commit action. Compare how it shares patterns with the session inspector without making the two scopes ambiguous. |
| Project Git Commits | **Source.** Rune has a flat list. Mac’s lane graph, commit table, branch/ref chips, and detail split are central to the surface. Implement lane drawing and compare graph line weight, branch colors, row-node alignment, author/time columns, filter, selection, resizable split, detail hierarchy, file changes and Copy SHA feedback. |
| Files tree | **Archived capture and source.** Rune has plainer rows and generic filter chrome. Mac has project/root context, extension-specific icons, selection, search and file actions. Compare indentation and disclosure, truncate paths intelligently, and check new/rename/delete/copy-path menus and errors as those are added. |
| Files editor | **Source.** Both use Monaco. Match surrounding breadcrumb, filename, dirty marker, editor and Save commands, Preview/Edit and Open in App, placeholder hierarchy, read/write error and binary/image paths. Native Linux verification should check editor keyboard focus and the handoff between editor and shell. |
| Issues | **Source and verify.** Compare list/detail boundary and widths, filter placement, row number/title/labels, timestamps and linked-session hints. Mac puts search and the segmented filters above the split, while Rune contains them in a fixed-width list. Match rendered issue body, label chips, existing linked session rows, Start Session and Open on GitHub prominence, and loading, missing CLI/auth, no filter results and no selection. |
| Skills and Rules ledger | **Source and verify.** Compare header hierarchy, indexed count, search, scope and sort controls; narrow row density; icon tiles; kind, scope, version and invocation chips; hover, selection and keyboard focus. Verify loading, no matches and empty catalog in both tools. |
| Skills and Rules detail | **Source and verify.** Compare docked inspector width, header and provenance metadata, read Markdown vs edit Monaco, selection placeholder, Save/cancel and unsaved or failed state. Keep shared layout consistent while preserving kind-specific metadata. |

[Mac Project Git](plans/mac-reference/project-git.md) · [Mac Files](plans/mac-reference/project-files.md) · [Mac Issues](plans/mac-reference/project-issues.md) · [Mac Knowledge](plans/mac-reference/project-knowledge.md) · [Rune UI source](../core/flotilla-rune-mvp/src/ui)

## Launchers, dialogs and Settings

| Surface | Gap and work |
| --- | --- |
| New Session | **Source and verify.** Both use a three-tile silhouette. Mac leads with a large borderless goal, compact checkout choice, adjacent Model/Effort chips and a Plan toggle. Rune adds a visible dialog title, bordered goal, persistent path, stacked model and effort controls, and Act/Plan pills. Match scrim/card elevation, focus, picker menus and command preview. Compare informational hierarchy for worktree location, branch, provider/model, effort and Plan. The Mac inline issue picker, image drop/paste and attachment strip require corresponding Rune routes. Confirm Launch versus Launch and Stay, progress, validation and error states. |
| Command Palette | **Source and verify.** Both are about 620 points wide. The Mac palette uses an edge-to-edge selection tint and color-coded icons, while Rune has an inset outlined selection and mostly monochrome icons. Compare scrim, search focus, command group and icon hierarchy, subtitle density, keyboard shortcut pills, selected row, unavailable/no-result states, scroll and keyboard dismiss/return. Grid and Board currently appear unavailable here despite working in the global bar. |
| Confirmation and recovery dialogs | **Source and verify.** Compare Delete Session and worktree options, Restart Fresh, risk copy, action order, destructive tint, default focus, Escape and pending/error treatment. Include project removal and Git discard when their workflows exist. |
| Session Handoff | **Source and verify.** Mac anchors the destination popover to the provider chip. Rune centers a 420-point handoff overlay. Compare the provider trigger and available/running/pending states, destination agent/model/effort controls, explanatory copy, in-progress affordance, confirmation/cancel and error/rollback feedback. Verify visual treatment with a real transition. |
| Settings shell | **Source.** Mac uses a separate settings window and an icon-led sidebar. Rune shows a 760 × 550 app overlay with a simpler list. The captured Mac window is 800 × 628 with a searchable, wider sidebar and version footer. Compare tab identity, sidebar widths, section headers, grouped form rows, switches, disabled explanations, and scroll behavior. Rune has Light, Dark and System but lacks Mac accent customization. |
| Settings sections | **Source and verify.** Compare General, Sessions, Terminal, Git & Worktrees and Coding Agents field by field where the behavior is shared. Check terminal font preview, configured executables/tool status, separators, and staged/unsaved states where shown. Notifications is an unavailable message in Rune; Permissions and iPhone Companion are macOS-only desktop entry points today. |
| Additional macOS entry points | **Source.** Track startup onboarding, workspace import/restore, keyboard shortcut help, menu bar and Dock attention and system notifications as explicit parity or platform decisions. Capture the Rune equivalents only where a matching entry point exists. |

[Mac New Session](plans/mac-reference/launcher.md) · [Mac Command Palette](plans/mac-reference/palette.md) · [Mac Handoff](plans/mac-reference/session-handoff.md) · [Mac Settings](plans/mac-reference/settings.md) · [Rune UI source](../core/flotilla-rune-mvp/src/ui)

## Implementation order and visual sign-off

1. **Home, Navigator and Focus Session Bar.** Establish contrast and type hierarchy in the three surfaces visible on most visits. Use the empty Home, mixed-status Focus, long-title Focus and many-projects fixtures as paired starting points.
2. **Apply the same control and surface vocabulary.** Extend the result to the global bar, project tool rail, group bar, inspector, Grid, Board, and dialogs. Reduce one-off fills and control styles only where the shared treatment fits the same role.
3. **Match structurally different surfaces.** Work through Review, Project Git, Files, Issues, and Knowledge. Restore the missing workflow controls before judging the resulting layout against Mac.
4. **Capture the full state matrix.** Use compatible logical sizes, matching seed data, paired Light and Dark, native Linux X11 and Wayland, a scaled display, and both default and compact windows. For live sessions, capture the same scripted terminal output, then separately verify a real provider’s prompts and recovery. Include keyboard, pointer, disabled and destructive states. Record decisions on native chrome and platform-only affordances.
5. **Use geometry to catch drift and visual inspection to approve the result.** Confirm the intended focal point at a glance and compare row/region alignment after controlling for chrome and fixture differences. Verify keyboard focus and key behavior through the normal entry points. Resolve or document unmatched capture anchors before using the gallery as a gate.

## First pass

The inventory above records the baseline. This pass restores the warm Home backdrop and a prominent empty-project card, gives project cards more space, condenses fleet scopes into one row, removes zero-count scope controls from empty fleets, and separates the Session Bar’s status, provider, title, metadata and actions. Add Project keeps the existing path flow.

| 1280 × 820 long-title fixture | Rune baseline | Rune after first pass | macOS reference |
| --- | ---: | ---: | ---: |
| First session row, top edge | 275 pt | 189 pt | 138 pt |
| Session title control width | 188 pt | 245 pt | ~566 pt |

The height recovered in the Navigator comes from keeping all four scopes in one row. The focused title is still constrained by always-visible metadata and actions. The five updated dark Rune fixtures and a populated Home rendered headlessly on macOS, and all 36 Rune tests passed with isolated tmux access. Light appearance and native Linux rendering of this pass remain to be checked.

## Home, Navigator and Focus follow-up

Home project cards now separate repository details from session attention and use the same project mark as the Navigator. Projects appear immediately below search in the Navigator, with the fleet scopes alongside New Session in the pinned footer. Expand All and Collapse All use the same persisted state as individual project disclosure.

The Focus Session Bar uses the available width to switch between full branch and worktree labels and compact icons with tooltips. It also shows elapsed time and links to a session’s associated issue when available. At 1280 × 820, the long-title fixture’s first session row starts at 139 pt and its title spans about 412 pt. At 1726 × 820, the title spans about 556 pt with metadata labels visible.

Headless verification on macOS covered empty and populated Home, Light Home, narrow and wide Focus, and collapsing and re-expanding the many-project fixture. Native Linux verification remains open.

## Functional and behavioral parity pass

- [x] **Grid layout & interactions:** Fixed `.on_layout` container height tracking so tiles distribute available height, wired dimensions-swatch hover preview, persisted dimensions and dim settings (`grid-preferences.json`), added `Cmd/Ctrl + Scroll` zoom and tile drag-to-reorder, and aligned offline tile labels with `recovery_state`.
- [x] **Board drop indicator:** Added the 28 pt bottom-of-column drop slot when dragging below the last card's midpoint (preserving within-column-only drag semantics).
- [x] **Terminal recovery state model:** Scoped `show_output_sessions` per session, retained exited `Terminal` instances for "Show Output", disabled `Restart` in fixture/unready/busy states, and shared `recovery_state` across Focus and Grid.
- [x] **Command Palette:** Fixed `Presentation` dispatch (`set_presentation` after collection check so Grid terminals attach), reset `selected_index` on query edit, and added dynamic `Handoff` entries.
- [x] **Review:** Wired `Inline` vs `SideBySide` and `wrap_lines` into `diff_file_with_options`, added `Git::diff_branch` for `Scope::Branch`, upgraded the file list to a searchable collapsible tree, added line-anchored comments with edit/delete, sent-history cues, per-session persistence, editable send-sheet preview + "Launch New Session with Review", and preserved `comment_draft` across same-session reopen.
- [x] **Checks:** Added a status dot on the `Checks` tab and an editable `fix_preview` step before sending `DeliverCiFix`.
- [x] **Project Git Commits:** Wired `graph_rows` with an 8-color `GRAPH_LANE_COLORS` palette, aligned lane gutters, branch/ref chips, `+add/-del` diff stats, and a draggable `project-git-splitter`.
- [x] **New Session launcher:** Added an inline `From Issue…` picker, removable linked-issue chip, and file/image path attachments strip.
- [x] **Shared visual system & surface hierarchy pass:** Updated Global Bar capsules and active Grid/Board accent states, added active Tool Rail orange tint and edge indicator, switched Navigator row selection to neutral elevated fill, upgraded the Focus recovery state to a 56 pt circular icon badge with capsule action pills, gave Inspector tabs stronger selected emphasis, and updated Command Palette rows to edge-to-edge selection with color-coded icons.
- [x] **Secondary surface parity (Overview, Tools, Settings):** Converted Project Overview masthead to a full-width header band and Context column to a single docked pane with hairline dividers; reordered Project Git tabs to `Changes` → `Commits`; moved Project Issues search/filters above the split; added extension-colored file badges and pane dividers to Files and Knowledge; resized Settings to 800 × 628 with a 220 pt sidebar, divider, and version footer.
- [ ] **Remaining Home widgets & platform verification:** Missing Home widgets (Loose Ends, Agent Screenshots, Streak, Today, Hot Files, Top Permissions) and native Linux X11/Wayland verification.

Verification on macOS: `flotilla-core` (`117` lib, `2` runtime integration, `4` session exit tests) and `flotilla-rune-mvp` (`4` lib, `35` binary tests) passed, and all five 1280 × 820 dark fixtures rendered headlessly. Native Linux verification remains open.
