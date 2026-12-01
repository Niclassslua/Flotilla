# Linux MVP Fixture Schema (L0)

## Overview

The fixture system converts `BoardDemoFixtures.swift` into platform-agnostic JSON files that seed both the Mac and Linux apps with deterministic demo data. This ensures the board, home dashboard, and all UI states render consistently across platforms for design review and testing.

Fixtures live in `fixtures/fleet/` and are keyed by environment variable (`FLOTILLA_DEMO_DATA=demo-name`) or hardcoded fallback.

## Design Goals

- **Platform agnostic:** JSON is loaded by both SwiftUI (Mac) and the Rust core (Linux).
- **Deterministic:** Every fixture produces the same session IDs, timestamps, and state across launches.
- **Complete:** Covers all `SessionStatus` values, all `SessionWaitingReason` values, all `AgentKind` types, and edge cases (crashed sessions, long titles, many projects).
- **Minimal:** No git worktree setup, no shell invocations, no file writes. The core loads fixtures into an in-memory store for demo mode only.

## Schema: Root Document

```json
{
  "version": "1.0",
  "projects": [ /* Project[] */ ],
  "sessions": [ /* Session[] */ ]
}
```

### Project

Mirrors `SessionKit.Project`:

```json
{
  "id": "UUID as string",
  "name": "Project name",
  "rootPath": "/absolute/path",
  "icon": {
    "type": "symbol" | "emoji" | "custom",
    "value": "SF Symbol name | emoji string | base64 PNG data"
  },
  "accentColor": "#RRGGBB" or null
}
```

**Notes:**
- `id` is a UUID string; for determinism, demos use seeded UUIDs (see section "Deterministic IDs" below).
- `rootPath` is absolute and would normally point to a real repository. In demo mode, paths are ignored by the core (no git operations).
- `icon` is optional; `null` or omitted uses the default.
- `accentColor` is optional; `null` or omitted uses the design system default.

### Session

Mirrors `SessionKit.Session`:

```json
{
  "id": "UUID as string",
  "title": "Session title",
  "goal": "Session goal / objective",
  "agent": "claudeCode" | "codexCLI" | "openCode" | "antigravity" | "cursorAgent",
  "model": "model slug" | null,
  "effort": "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra" | null,
  "projectID": "UUID as string" | null,
  "workingDirectory": "/absolute/path",
  "worktree": {
    "branchName": "feature/name",
    "worktreePath": "/absolute/worktree/path",
    "baseCheckoutPath": "/absolute/base/path"
  } | null,
  "status": "working" | "waitingForInput" | "readyForReview" | "crashed" | null,
  "waitingReason": "permission" | "question" | "planApproval" | null,
  "statusChangedAt": "ISO8601 timestamp" | null,
  "startingMode": "act" | "plan",
  "createdAt": "ISO8601 timestamp",
  "lastActiveAt": "ISO8601 timestamp"
}
```

**Notes:**
- `id` uses deterministic seeding; see below.
- `status` is `null` for sessions that have not started (they appear as "unstarted" in the UI).
- `waitingReason` is **only** populated when `status` is `"waitingForInput"`; in all other statuses it must be `null`.
- `createdAt` and `lastActiveAt` define idle time (shown on cards as "X minutes ago"). Timestamps must be ISO8601.
- `worktree` is `null` for general sessions (project-less, no branch) or sessions that have not started.
- `model` and `effort` are session-level overrides; `null` means use the agent's default.

## Deterministic IDs

For fixtures to be reproducible and cacheable, session and project IDs are **seeded**, not random:

```
Session at index N:   UUID(uuid: (0xDE, 0xD0, 0x00, 0x00, ..., N))
Project (single):     UUID(uuid: (0xDE, 0x30, 0x00, 0x00, ..., 0xFF))
```

This matches `BoardDemoFixtures.sessionID(at:)` and `projectID`.

## Fixtures

### `fixtures/fleet/empty.json`

- Zero projects, zero sessions.
- Validates that the board renders when empty.

### `fixtures/fleet/mixed-statuses.json`

- One project ("Flotilla").
- Thirteen sessions covering:
  - **Statuses:** `working` (2), `waitingForInput` (3), `readyForReview` (2), `crashed` (1), `nil` (2).
  - **Waiting reasons:** `permission`, `question`, `planApproval` (each under `waitingForInput`).
  - **Agents:** All five agents represented.
  - **Idle times:** Mix of recent (0 min), medium (4–27 min), and old (41–96 min).
  - **General sessions:** Two sessions without a `projectID` (floating).
- Timestamps are relative to "now" via the formula: `createdAt = now - (idleMinutes + 90) minutes`, `lastActiveAt = now - idleMinutes minutes`.

### `fixtures/fleet/many-projects.json`

- Five projects (Flotilla, Backend, Frontend, Infra, Docs).
- Twelve sessions distributed across projects, with varied statuses and agents.
- Tests the multi-project navigator and project filtering.

### `fixtures/fleet/long-titles.json`

- One project.
- Five sessions with titles and goals long enough to test text wrapping, truncation, and overflow in card layouts.
- Example titles: "Design and implement the advanced error recovery system that gracefully handles transient network failures and partial data corruption scenarios"

### `fixtures/fleet/crashed.json`

- One project.
- Six sessions in `crashed` status, each with realistic error messages in the last-output field (served via the screen reader in the Mac, or stored in the fixture for Linux).
- Tests crash recovery UI, error display, and the crashed column on the board.

---

## Loading in the Mac App

**Environment variable:** `FLOTILLA_DEMO_DATA=<fixture-name>`

Example: `FLOTILLA_DEMO_DATA=mixed-statuses make run-ephemeral`

**Mechanism:**
1. `AppEnvironment` checks the `FLOTILLA_DEMO_DATA` env var.
2. If set, `BoardDemoFixtures` reads `fixtures/fleet/<fixture-name>.json` from the bundle.
3. The JSON is decoded into `Decodable` `Project` and `Session` structs (or via a temporary adapter).
4. The fleet is seeded into an in-memory `SessionRepository` (no database writes).
5. `BoardDemoScreenReader` supplies the `lastOutput` for each session (from a parallel lookup table, or from an `output` field in the JSON if supported).

**Key change:** Instead of calling `BoardDemoFixtures.seed(into:)`, which builds git worktrees and runs shell commands, the app decodes the JSON and seeds the in-memory store directly. Git operations are skipped (demo mode does not need real branches).

---

## Loading in the Linux App

**Environment variable:** `FLOTILLA_DEMO_DATA=<fixture-name>`

**Mechanism:**
1. The Rust core's initialization code checks `FLOTILLA_DEMO_DATA`.
2. If set, the core reads `fixtures/fleet/<fixture-name>.json` from the filesystem (or bundle).
3. The JSON is deserialized into Rust equivalents of `Project` and `Session`.
4. The in-memory store is populated; no database writes occur.

**Path resolution:** 
- In a release build, fixtures are embedded in the binary or located relative to the executable.
- In development, fixtures are read from the workspace root: `./fixtures/fleet/`.

---

## Format Decisions

### ISO8601 Timestamps

All timestamps use the format `"YYYY-MM-DDTHH:MM:SSZ"` (UTC, no timezone offset). This is the standard for JSON APIs and is unambiguous across platforms.

Example: `"2026-01-15T14:30:45Z"` (2:30:45 PM UTC on Jan 15, 2026).

### Why no last-output / screen-reader data in JSON?

The `lastOutput` field (the agent's last visible line) is specific to the **Mac** design review: it fills the bottom line of every card so the UI does not render blank or truncated. On Linux, that line is not part of the initial design. Future fixtures can include an optional `output` field if Linux needs it, but for L0 we keep the schema minimal.

**Mac:** `BoardDemoScreenReader` maintains a lookup table (from `BoardDemoFixtures.specs`) that the UI queries. This table is **not in JSON** — it stays in `BoardDemoFixtures.swift` and is loaded alongside the JSON.

### Why UUIDs as strings, not binary?

- JSON does not have a native UUID type; strings are portable and human-readable.
- Decoders in Swift and Rust can parse them directly into native UUID/GUID types.
- Easier to debug and validate in JSON editors.

### Why absolute paths?

Demo fixtures do not perform git operations, so paths are informational only. Absolute paths are used to match the production `Session` model and avoid ambiguity. The core ignores them in demo mode.

---

## Usage: Mac App

### Setup

1. Place fixture files in `Flotilla/Resources/Fixtures/fleet/` (or embed via `Flotilla.xcodeproj`).
2. Update `BoardDemoFixtures` to check for JSON files:
   ```swift
   if let demoDataName = ProcessInfo.processInfo.environment["FLOTILLA_DEMO_DATA"],
      let jsonData = loadFixture(demoDataName) {
       let decoder = JSONDecoder()
       decoder.dateDecodingStrategy = .iso8601
       let fleet = try decoder.decode(Fleet.self, from: jsonData)
       for project in fleet.projects { try repository.save(project) }
       for session in fleet.sessions { try repository.save(session) }
   }
   ```

### Launch

```bash
FLOTILLA_DEMO_DATA=mixed-statuses make run-ephemeral
```

The app boots with the fixture fleet in an in-memory store. All Kanban, home, and session views render against the fixture data.

---

## Usage: Linux App

Similar to the Mac, the Linux core's initialization checks `FLOTILLA_DEMO_DATA` and loads the JSON fixture into the in-memory session store. No database writes occur during demo mode.

---

## Testing

**Automated:** A test helper fixture-loads each JSON file and validates it decodes correctly and that all sessions have consistent `createdAt ≥ lastActiveAt` and proper status/waiting-reason rules.

**Manual:** Boot the app with each fixture and verify:
- All sessions appear on the board in their expected columns.
- Idle times and "X minutes ago" readouts match the createdAt/lastActiveAt delta.
- The home dashboard renders all statuses, agents, and idle times.
- Project filtering and navigation work.
