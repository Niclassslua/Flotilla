# Settings checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `mixed-statuses` at `800 × 628`. [SettingsView](../../../Flotilla/Features/Settings/SettingsView.swift) · [SettingsViewModel](../../../Flotilla/Features/Settings/SettingsViewModel.swift) · [Rust settings](../../../core/flotilla-core/src/settings.rs)

## Controls and order

`NavigationSplitView` (`SettingsView`, `com_apple_SwiftUI_Settings_window`, default `800 × 628`) with searchable sidebar of 9 tabs (`settings.sidebar.<tab>`):
1. `settings.sidebar.general` — Worktree base directory (`Settings.WorktreeBaseDirectory`), sidebar/rail label visibility, workspace grid density.
2. `settings.sidebar.appearance` — Theme (`Settings.AppearancePicker`: System, Dark, Light), custom accent color, Liquid Glass toggle.
3. `settings.sidebar.permissions` — macOS-only Screen Recording permission (`Settings.ScreenRecordingPermissionRow`, `Settings.GrantScreenRecordingPermission`, `Settings.OpenScreenRecordingSettings`, `Settings.RefreshScreenRecordingPermission`).
4. `settings.sidebar.sessions` — Default coding agent, default effort, worktree default.
5. `settings.sidebar.terminal` — Font size, scrollback, Option-as-Meta, editor font size.
6. `settings.sidebar.git` — Worktree on session delete (`Settings.WorktreeOnSessionDelete`: Ask, Keep, Delete), delete branch with worktree, show CI before session commits.
7. `settings.sidebar.notifications` — Delivery (`Settings.NotificationDeliveryPicker`), sound, privacy, Dock badge, menu bar extra, CI failure alerts.
8. `settings.sidebar.companion` — macOS-only iPhone Companion pairing, QR, Tailscale/LAN, speech dictation.
9. `settings.sidebar.agents` — Per-agent (`claudeCode`, `codexCLI`, `openCode`, `antigravity`, `cursorAgent`) executable path, default args, auth/health status, `git`/`gh`/`tmux` diagnostics.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Press `Toolbar.Settings` (or `⌘,`). | Opens `SettingsView` with 9 sidebar tabs; `general` selected by default. | `SettingsView`, `settings.sidebar.<tab>` | `settings-modal` |
| Change `Settings.AppearancePicker`, `Settings.WorktreeBaseDirectory`, `Settings.WorktreeOnSessionDelete`. | Settings persist immediately (`SettingsStoring`) and take effect on reopen. | `Settings.AppearancePicker`, `Settings.WorktreeBaseDirectory`, `Settings.WorktreeOnSessionDelete` | `settings-modal` |
| Check platform-specific tabs (`permissions`, `companion`). | Linux/Windows Rune hides or marks macOS-only Screen Recording and iPhone Companion capabilities as unavailable via runtime capabilities. | `settings.sidebar.permissions`, `settings.sidebar.companion` | `settings-modal` |

## Light / System Appearance Notes

- `Settings.AppearancePicker` exposes **System**, **Dark**, and **Light**.
- Named `--fixture` launches force Dark appearance in `FlotillaApp`; non-fixture launches follow `AppSettings.appearance`.
- On Linux/Windows, map Liquid Glass surfaces (`FlotillaGlassTint.*`) to opaque `FlotillaColors.surface` / `FlotillaColors.canvas` tokens for both dark and light palettes.

## Verification

Captured on `mixed-statuses`: [Settings PNG](captures/mixed-statuses.settings.dark.800x628@1x.mac.png) · [Settings AX](captures/mixed-statuses.settings.dark.800x628@1x.mac.ax.json).
