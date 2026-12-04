# Command Palette checklist

Reference commit `fbabf39f0c7fdfd3b27634ece159f0ced3f414f7`. Start with **mixed-statuses**, Flotilla → Working: Dashboard refactor. Repeat focus assertions in the [disposable Git profile](README.md) with its live terminal.

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune baseline |
| --- | --- | --- | --- |
| From Focus press ⌘K or click the global bar Palette button. | Centered overlay with focused search, Escape hint, a highlighted result and grouped actions/projects/sessions. The palette lists all matching workspace commands and filters handoff by available destinations. Project-scoped commands still require project context when invoked. Compare the [menu command checklist](shell-and-commands.md). | `CommandPaletteView`, `CommandPalette.Search`, `Toolbar.CommandPalette` | L6 adds the palette |
| Type `Notification system`, then use arrows and Return. | Filtered session results appear. Return activates the highlighted result, dismisses the overlay and opens the corresponding Focus. Filtering alone preserves the current selection. | `CommandPalette.Row-<title>`, `SessionRow-<title>` | L6 |
| Reopen and type `New Session`, then Return. | Palette is replaced by the launcher. Check actual keyboard focus. In the AX activation run below, the Goal field appeared and focus was reported on the underlying handoff menu. | `CommandPalette.Row-New session`, `CreateSession.GoalField` | L5/L6 |
| Press Escape from the focused palette field, then try scrim and interior clicks. | Escape and scrim dismiss. Interior clicks remain inside the overlay. Compare AX focus to actual input routing after dismissing. The shell's dismiss method clears the overlay, and the test checks visibility rather than first-responder restoration. | `FlotillaShell.overlayPresentation`, `EscapeKeyCatcher` | L6 |

See [capture index](README.md) for live results. The [palette source](../../../Flotilla/Features/CommandPalette/CommandPaletteView.swift) and [dismissal tests](../../../FlotillaUITests/OverlayDismissalUITests.swift) cover the remaining expectations.

## Live verification

The toolbar button put AX focus on `CommandPalette.Search`. Setting the search value filtered to Working: Notification system, and pressing the result opened that Focus. Pressing New session in the palette visibly replaced it with New Session, but AX focus reported `SessionBar.Handoff.Working: Notification system` behind the launcher. Confirm physical keyboard focus before requiring that transition to match on Linux. [Initial PNG](captures/mixed-statuses.palette.dark.1280x820@1x.mac.png) · [Initial AX](captures/mixed-statuses.palette.dark.1280x820@1x.mac.ax.json) · [Filtered PNG](captures/mixed-statuses.palette-filtered.dark.1280x820@1x.mac.png) · [Filtered AX](captures/mixed-statuses.palette-filtered.dark.1280x820@1x.mac.ax.json) · [Selected PNG](captures/mixed-statuses.palette-selected.dark.1280x820@1x.mac.png) · [Selected AX](captures/mixed-statuses.palette-selected.dark.1280x820@1x.mac.ax.json) · [Transition PNG](captures/mixed-statuses.palette-to-launcher.dark.1280x820@1x.mac.png) · [Transition AX](captures/mixed-statuses.palette-to-launcher.dark.1280x820@1x.mac.ax.json)

Arrow/Return key routing, Escape, clicks and first-responder restoration remain source or test evidence.
