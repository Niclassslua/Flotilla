# Session Handoff checklist

Reference commit `db02ef755015e26ec715e26ec715e48d59409560348c5049`. Captures use `mixed-statuses` at `1280 × 820`. [HandoffService](../../../Flotilla/Services/HandoffService.swift) · [SessionBar](../../../Flotilla/Features/Session/SessionBar.swift) · [Session Handoff doc](../../session-handoff.md)

## Controls and order

Inside `SessionBar-<title>`:
- `SessionBar.Handoff.<title>` (`AXMenuButton`, label `"Agent: <agent.displayName>"`) — opens a menu listing eligible destination agents (those conforming to `TranscriptWriting`, excluding the current agent when the source conforms to `TranscriptReading`).
- When the source agent cannot be handed off (e.g. OpenCode as source, or no native `agentSessionID` yet), the menu explains or disables ineligible targets rather than offering an impossible move.

## Checklist

| Start and action | Check navigation, focus, and availability | Mac view and ID | Rune target |
| --- | --- | --- | --- |
| Open `SessionBar.Handoff.<title>` on a Claude Code / Codex / Antigravity / Cursor session. | Menu lists writable destination agents (`claudeCode`, `codexCLI`, `antigravity`, `cursorAgent`, `openCode` excluding self). | `SessionBar.Handoff.<title>` | `session-handoff-menu` |
| Trigger handoff to another agent. | `HandoffService.perform` transcodes source transcript → `CanonicalEntry` → destination format, writes destination transcript, records `PendingHandoff`, stops source, and launches destination. | `HandoffService` | `core/flotilla-core/src/transcript` |
| Destination exits within probation window (`probationWindow`). | `HandoffService.rollback` restores the original agent and `agentSessionID` onto the preserved source transcript without data loss. | `HandoffService.rollback(_:)` | `core/flotilla-core/src/transcript` |
| Destination survives probation window. | `HandoffService.finalize` deletes the source transcript and clears `PendingHandoff`. | `HandoffService.finalize(_:)` | `core/flotilla-core/src/transcript` |

## `flotilla-core` Service Contract

`core/flotilla-core/src/transcript/` already contains the codec layer; wire the transaction lifecycle into `flotilla-core` session commands:
- `plan_handoff(session_id, target_agent) -> Result<HandoffPlan, HandoffError>` (checks `sourceNotReadable`, `targetNotWritable`, `noNativeSession`, `sourceNotFound`, `emptySource`).
- `perform_handoff(plan) -> Result<PendingHandoff, HandoffError>` (transcodes, writes destination, persists `PendingHandoff`, stops old PTY, starts new PTY).
- `finalize_handoff(session_id)` (on probation timer expiry) and `rollback_handoff(session_id)` (on early process exit during probation, including launch-time recovery if app restarted during probation).

## Verification

Captured on `mixed-statuses`: [Handoff Menu PNG](captures/mixed-statuses.handoff.dark.1280x820@1x.mac.png) · [Handoff Menu AX](captures/mixed-statuses.handoff.dark.1280x820@1x.mac.ax.json).
