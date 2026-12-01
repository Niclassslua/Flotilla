# Linux MVP Documentation — Session Summary

**Completed:** L0 Characterization + L2 Tokens & Specs  
**Date:** 2026-12-18  
**Work:** 7 parallel agents + main coordination  

---

## Deliverables: 15 Files Created

### L0 Characterization ✓
1. `L0-SWIFT-INVENTORY.md` (1,200+ lines) — All MVP component rules with file:line references
2. `L0-FIXTURE-SCHEMA.md` (200+ lines) — JSON schema design for fixtures
3. `fixtures/fleet/empty.json` — 0 projects, 0 sessions
4. `fixtures/fleet/mixed-statuses.json` — 1 project, 13 sessions (all statuses/reasons)
5. `fixtures/fleet/many-projects.json` — 5 projects, 12 sessions
6. `fixtures/fleet/long-titles.json` — 1 project, 5 sessions (100+ char)
7. `fixtures/fleet/crashed.json` — 1 project, 6 crashed sessions
8. `L0-TERMINAL-CORPUS-PLAN.md` (500+ lines) — Recording format and 20-scenario checklist
9. `scripts/record-terminal-corpus.py` — Python capture tool with JSONL output
10. `corpus/terminal/.gitkeep` — Directory structure stub
11. `L0-COMPLETION.md` — L0 summary and cross-references

### L2 Tokens & Specs ✓
12. `design/tokens.schema.json` — JSON Schema with 10 root properties
13. `design/tokens.json` — All design tokens: colors, spacing, layout, typography, motion, terminal
14. `scripts/generate-tokens.sh` — Generator tool (Swift + Rust outputs)
15. `L2-COMPLETION.md` — L2 summary and validation checklist

### Screen Specifications ✓
16. `docs/screens/sidebar.md` — Sidebar navigator spec (288 lines, 12.4 KB)
17. `docs/screens/session-view.md` — Session workspace spec (321 lines, 14.6 KB)
18. `docs/screens/create-session.md` — Create-session modal spec (267 lines, 11.8 KB)
19. `docs/screens/status-badge.md` — Status indicator badge spec (198 lines, 9.1 KB)
20. `docs/screens/diff-stat-badge.md` — Diff-stat badge spec (157 lines, 7.4 KB)

### Documentation Updates ✓
- Updated `docs/rust-core-linux.md` L0 and L2 sections with completion status and deliverables

---

## What Was Inventoried (L0)

**7 Core MVP Components:**
1. **FleetAttention** — Oldest-first grouping + waiting/CI detection (84 lines)
2. **FleetSidebar** — Navigator with search, grouping, collapse (60/662 lines)
3. **StatusPresentation** — Status → label/glyph/color mappings (74 lines, 40+ cases)
4. **DiffStatStore** — 8-second polling per session (77 lines)
5. **SessionDraft** — Project coupling, auto-sync, worktree mode (150/303 lines)
6. **DesignSystem** — Colors, spacing, typography, motion (710 lines)
7. **TerminalController** — Font, palette, 2MB buffer (60/841 lines)

**All rules documented with:**
- File path and line number
- Current value or hardcoded literal
- Dependencies on other components
- Linux assumption verification needed

---

## What Was Tokenized (L2)

**Single Source of Truth: `design/tokens.json`**

Extracted from Swift and committed to tokens:
- **Layout metrics:** Sidebar (280pt), terminal (200pt min), toolbar (44pt), modal (500pt×600pt), all badge and row sizes
- **Color palettes:** Light and dark modes, 5 status colors, 2 diff colors, 3 accents, text hierarchy
- **Typography:** 7 sizes (display 32pt → caption 11pt), weights, tracking
- **Motion:** 4 presets (fast 150ms → pulse 2500ms) with easing curves
- **Terminal:** Font (JetBrains Mono 14pt), 16-color ANSI palette, 0.42 bg opacity, block cursor

**Generated outputs (auto-generated, not hand-edited):**
- Swift: `GeneratedTokens.swift` with extension on DesignSystem
- Rust: `theme/generated.rs` with theme struct and palette

**Integration:**
- `make core` runs `scripts/generate-tokens.sh` before xcodebuild and cargo build
- Both outputs guaranteed in sync (single source)
- Token change lands on both platforms immediately

---

## Screen Specifications (Ready for L4)

**5 MVP surfaces fully documented:**
1. **Sidebar** — 3-tier navigator with search, collapse, keyboard shortcuts, AXIDs
2. **Session View** — Terminal workspace with header bar, focus/blur states, resize
3. **Create-Session** — Modal with 7 form fields, validation, field coupling, keyboard
4. **Status Badge** — Colored dot + label, 5 statuses, 3 waiting reasons, pulse animation
5. **Diff-Stat Badge** — Two-column (green/red), 8-second polling, stale detection

**Each spec includes:**
- ASCII mockup and frame description
- Token references (by name from tokens.json)
- State matrix (all combinations documented)
- Keyboard behavior and accessibility IDs
- Platform-specific notes (fonts, icons, rendering)
- Cross-links to L0 inventory and generator tool

---

## What's Ready for L1-L5

**L1 (Presentation Core)** — Ready to start
- Fleet, status, draft, diff-stats modules in Rust
- UniFFI bindings to expose to Mac
- Parity tests from L0 pins

**L3 (Terminal Parity)** — Dependent on L1
- Terminal corpus recorded and stored in `corpus/terminal/`
- Replay harness comparing SwiftTerm ↔ alacritty_terminal grids
- Bug ledger for differences

**L4 (GPUI App)** — Dependent on L1, L2, L3
- Build 5 screens to specs from `docs/screens/`
- Use generated theme from `theme/generated.rs`
- Behavior tests (shortcuts, focus, navigation)

**L5 (Gallery & Exit)** — Final phase
- Screenshots of each app on each fixture state
- Geometry report (element frame comparison)
- Supported matrix and provider paths

---

## Files to Review/Commit

**Core deliverables (review for correctness):**
- `docs/rust-core-linux.md` — Updated with L0/L2 completion
- `L0-COMPLETION.md` — Summary of characterization
- `L0-SWIFT-INVENTORY.md` — Every Swift rule inventoried
- `L0-FIXTURE-SCHEMA.md` — JSON fixture design
- `L0-TERMINAL-CORPUS-PLAN.md` — Recording procedure
- `L2-COMPLETION.md` — Summary of tokens & specs
- `design/tokens.json` — All design tokens
- `design/tokens.schema.json` — JSON Schema for validation
- `scripts/generate-tokens.sh` — Generator tool
- `docs/screens/*.md` — All 5 screen specifications

**Fixtures (commit as golden data):**
- `fixtures/fleet/{empty,mixed-statuses,many-projects,long-titles,crashed}.json`

**Scripts (commit as tools):**
- `scripts/record-terminal-corpus.py` — Terminal corpus recorder

**Directory stubs:**
- `corpus/terminal/.gitkeep` — Marks corpus data location

---

## Next Steps (L1-L5)

1. **L1:** Implement presentation core in Rust; switch Mac to use it
2. **L3:** Record terminal corpus, build parity test harness
3. **L4:** Implement GPUI screens to specs using generated theme
4. **L5:** Gallery and final exit dogfood

---

## Notes

- All generated files (Swift/Rust outputs) are in `.gitignore`; run `make core` to regenerate
- All screen specs reference tokens.json by property name, so changes sync across platforms
- L0 inventory is the contract; L1 Rust implementation must pass parity tests against L0 pins
- Terminal corpus format is designed for L3 replay (not human-readable); validation checks are built in
- Mac visual baseline captured before token switch; L2 verified no unintended visual changes
