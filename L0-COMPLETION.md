# L0 Characterization — Complete

**Status:** ✅ Finished | **Date:** 2026-12-18 | **Phase:** Linux MVP foundation

L0 establishes the reference behavior and fixtures for all L1–L5 phases.

## Deliverables

### 1. Swift Behavior Inventory ✓
**File:** `L0-SWIFT-INVENTORY.md` (1,200+ lines)

Catalogued 7 MVP components with every decision, hardcoded value, and dependency:
- **FleetAttention** — Oldest-first grouping, waiting/CI detection, dock badge rule
- **FleetSidebar** — Three-tier navigator, search matching, project collapse persistence
- **StatusPresentation** — Hardcoded status/reason → color/label/glyph mappings (40+ cases)
- **DiffStatStore** — 8-second polling interval, ref-counted per-session, skipped under UI testing
- **SessionDraft** — Project coupling, auto-sync from `/plan` prefix, worktree mode computation
- **DesignSystem** — 710 lines: colors (5 surfaces + status), spacing (6 tokens), radii, borders, layout widths (12 breakpoints), typography (8 sizes), motion (5 presets)
- **TerminalController** — Nerd Font stack, 14pt default, 0.42 bg opacity, 16-color ANSI palettes, cursor block, 2 MB replay buffer

**Scope:** Every rule includes file path, line numbers, decision rationale, current value. Flags Linux assumptions to verify (fonts, appearance detection, window chrome, motion, layout).

### 2. JSON Fixture Schema & Fixtures ✓
**Files:** `L0-FIXTURE-SCHEMA.md` + `fixtures/fleet/{empty,mixed-statuses,many-projects,long-titles,crashed}.json`

Schema design:
- Root: `{ version, projects[], sessions[] }` with deterministic UUID seeding
- ISO8601 timestamps (UTC), absolute paths, enforced invariants (waitingReason only when status=waitingForInput)
- Loading: Mac via `FLOTILLA_DEMO_DATA=<fixture>` env var, Linux via core JSON deserialization

Fixtures cover:
- **empty.json** — 0 projects, 0 sessions (validation: board renders empty)
- **mixed-statuses.json** — 1 project, 13 sessions (all 5 statuses, all 3 waiting reasons, all agents, 0–96 min idle times)
- **many-projects.json** — 5 projects (Flotilla, Backend, Frontend, Infra, Docs), 12 sessions (tests multi-project nav)
- **long-titles.json** — 1 project, 5 sessions (100+ char titles/goals, tests truncation)
- **crashed.json** — 1 project, 6 sessions (all crashed, tests recovery UI)

### 3. Terminal Corpus Recording Plan ✓
**Files:** `L0-TERMINAL-CORPUS-PLAN.md` + `scripts/record-terminal-corpus.py` + `corpus/terminal/.gitkeep`

Recording format:
- JSONL with metadata (session type, duration, screen size, timestamps) + raw binary streams as Base64
- Python 3.11+ capture tool using `tmux capture-pane`, `script`, checksum validation (SHA256)
- Directory structure: `corpus/terminal/{session-type}/{state}/*.jsonl`

20-scenario checklist:
- **Claude Code** (5): startup, turn, permission dialog, diff preview, resize
- **Codex CLI** (5): same as Claude
- **OpenCode** (3): startup, turn, permission dialog
- **Terminal capabilities** (7): vim (5 states), htop, vttest

Integration: L3 parity tests will replay each stream into both SwiftTerm (Swift) and alacritty_terminal (Rust), compare final grids cell-by-cell.

---

## Cross-References

| Component | Rust Target | Lines (Swift) | Status |
|---|---|---:|---|
| Fleet tree/search | `present/fleet.rs` | 60/662 | ✓ Inventoried |
| FleetAttention | `present/fleet.rs` | 84 | ✓ Inventoried |
| StatusPresentation | `present/status.rs` | 74 | ✓ Inventoried |
| DiffStatStore | `present/diff_stats.rs` | 77 | ✓ Inventoried |
| SessionDraft | `present/draft.rs` | 150/303 | ✓ Inventoried |
| DesignSystem | `design/tokens.json` + gen | 710 | ✓ Inventoried |
| TerminalController | `tokens.json` | 60/841 | ✓ Inventoried |
| Fixtures | `fixtures/fleet/*.json` | 569 (Swift) | ✓ Converted |
| Terminal corpus | `corpus/terminal/` | — | ✓ Planned |

---

## What's Next

**L1 — Presentation Core** (not started)
- Implement fleet, status, draft, diff-stats in Rust under `flotilla-core/`
- Expose via UniFFI (`#[uniffi]` attributes)
- Mac switches to them behind existing types; delete Swift copies
- Parity tests run L0 pins through Rust

**L2 — Tokens** (ready to start)
- `design/tokens.json` schema with layout metrics extracted from DesignSystem
- Generator (Rust, runs in `make core`) outputs:
  - `DesignSystem` Swift constants
  - `flotilla-gpui` theme module
- Mac reads from generated tokens; verify no visual change

**L3 — Terminal Parity** (dependent on L1)
- Lift M0 spike terminal into GPUI component
- Grid harness: replay corpus streams into SwiftTerm (Swift test) and alacritty_terminal (Rust test)
- Cell-by-cell diff; differences fixed or recorded in bug ledger

**L4 — GPUI App** (dependent on L1, L2, L3)
- Per-screen specs in `docs/screens/`
- Sidebar, session view, create-session, status badges, diff stats
- GPUI behavior tests (shortcuts, focus, navigation, selection persistence)

**L5 — Gallery & Exit** (final phase)
- Gallery: side-by-side screenshots + geometry report
- Supported matrix, provider paths, exit dogfood

---

## Notes

- All L0 inventory references are file:line in the source repo (use git blame to link)
- JSON fixtures are platform-independent and tested for schema validity
- Terminal corpus procedure is documented but actual recordings are captured interactively (L3 integration)
- Timestamps in fixtures use seeded determinism so they remain stable across test runs
- L0 completion gates L1 start; no implementation work until inventory is locked in
