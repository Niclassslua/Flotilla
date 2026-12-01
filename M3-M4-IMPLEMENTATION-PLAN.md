# M3/M4 Completion Plan — Working Apps by End

**Goal:** After M3/M4, Linux MVP (GPUI) is fully functional and feature-complete. Mac app cuts over to Rust core.

---

## Phase Breakdown

### M3: Linux MVP (GPUI) — Full Implementation

**L4a: Core Views (1-2 days)**
- `views/sidebar.rs` — Complete session navigator
  - FleetAttention grouping from Rust core
  - Search + filter with case-insensitive matching
  - Project collapse/expand with persistence (local storage)
  - Status badge coloring from `present_status()`
  - Keyboard navigation (arrows, Enter, Escape)
  - Selection state management
- `views/session.rs` — Terminal workspace
  - Terminal grid rendering (alacritty_terminal emulator)
  - Session header (title, status badge, agent/model/effort)
  - PTY input/output handling
  - Resize event handling
  - Scrollbar for terminal history
- `views/create_session.rs` — Session creation modal
  - Form fields: title, goal, project, agent, model, effort
  - Field validation (title required)
  - Field coupling (project change clears goal if different)
  - Submit → create session via core API
  - Cancel → close modal
- `views/badges.rs` — Status + diff badges
  - `StatusBadge`: colored dot + label, 2.5s pulse on waiting
  - `DiffBadge`: green/red columns, 8s polling

**L4b: App Shell (1 day)**
- `main.rs` — App initialization
  - Load `theme/generated.rs` and apply globally
  - Initialize fixture loader (empty.json, mixed-statuses.json, etc.)
  - Create window (1280×960, dark theme)
  - Connect sidebar ↔ session view (selection)
- `state.rs` — GPUI model state
  - `AppState`: current_session, sidebar_items, modal_open, search_query
  - Implement `Model` trait for reactive updates
- `actions.rs` — Event handlers
  - Select session → update AppState
  - Open create modal → show form
  - Submit form → call `core::present_fleet()` to validate
  - Terminal input → forward to PTY
  - Resize → recalculate layout

**L4c: Core Integration (1 day)**
- Link `flotilla-core` to `flotilla-gpui`
- Call Rust core functions:
  - `present_fleet(sessions, ci_failing)` → populate sidebar
  - `present_status(status)` → badge colors
  - `poll_diff_stat(session_id, worktree)` → diff counts
- Error handling (graceful fallbacks if core fails)

**L4d: Fixture System (0.5 days)**
- Load JSON fixtures at startup
  - Parse `fixtures/fleet/empty.json`, etc.
  - Convert JSON → internal Session types
  - Display in sidebar + available for session view
- Environment variable: `FLOTILLA_FIXTURE=empty` selects fixture

**L4e: Keyboard + Accessibility (0.5 days)**
- Arrow keys navigate sidebar
- Enter selects session
- Ctrl+N opens create modal
- Escape closes modal/deselects
- Tab cycles focus (sidebar → session → buttons)
- Screen reader labels on all elements

**L4f: Testing + Polish (1 day)**
- Test all 5 surfaces with all 5 fixtures
- Verify colors match tokens.json exactly
- Verify spacing/layout matches screen specs
- Fix rendering bugs
- Performance optimization

**Total L4 (Linux): ~5-6 days**

---

### M4: Mac Cutover to Rust Core — Full Integration

**M4a: UniFFI Setup (1 day)**
- Create `.udl` file defining FFI interface
  - `FleetPresentation` struct (waiting, review, crashed, working lists)
  - `StatusPresentation` struct (label, color, glyph)
  - `DiffStat` struct (added, removed, modified)
  - Export functions: `present_fleet()`, `present_status()`, `poll_diff_stat()`
- Generate Swift bindings: `uniffi-bindgen generate`
- Link Rust library to Xcode project

**M4b: Mac Bridge Complete (1-2 days)**
- Update `Bridge.swift`:
  - `RustFleetService.presentFleet()` → calls `FleetPresentation` from Rust
  - `RustStatusService.present(status)` → calls `present_status()` from Rust
  - `RustDiffStatService.poll()` → calls `poll_diff_stat()` from Rust
  - Type mapping: Rust UUID ↔ Swift UUID, enums ↔ enums
- Update SwiftUI views to use bridge:
  - `FleetSidebar.swift` → replace hardcoded logic with `RustFleetService.presentFleet()`
  - `StatusBadge.swift` → replace color computation with `RustStatusService.present()`
  - `DiffStatBadge.swift` → replace polling with `RustDiffStatService.poll()`
- Keep UI rendering identical (no visual changes)

**M4c: Behavioral Parity Tests (1 day)**
- For each service, write test comparing old Swift logic vs new Rust core
  - FleetAttention grouping: test with 20 session mix → same groups
  - Status colors: test all 5 statuses → same RGB values
  - Diff polling: test timing → same 8-second interval
- Run tests: `make test` passes all

**M4d: Before/After Screenshots (0.5 days)**
- Take screenshots of Mac app before cutover (old Swift logic)
- Take screenshots after cutover (new Rust logic)
- Compare pixel-by-pixel: should be identical
- If differences found, debug and fix

**M4e: Device Testing (0.5 days)**
- Test on Mac with various fixtures
- Verify keyboard navigation still works
- Verify dock badge updates correctly
- Verify no regressions in performance

**Total M4 (Mac): ~3-4 days**

---

## Detailed Implementation Checklist

### L1 Rust Core (Already Done ✓)
- [x] `present/fleet.rs` — grouping + dock badge
- [x] `present/status.rs` — status → badge properties
- [ ] `present/draft.rs` — session creation rules (TODO: needs BranchNaming logic)
- [ ] `present/diff_stats.rs` — polling logic (TODO: needs GitService integration)

### L4 GPUI Surfaces (TODO)
- [ ] `views/sidebar.rs` — 400 lines, full navigator
- [ ] `views/session.rs` — 600 lines, terminal + header
- [ ] `views/create_session.rs` — 300 lines, form modal
- [ ] `views/badges.rs` — 200 lines, indicators
- [ ] `main.rs` — 200 lines, app shell
- [ ] `state.rs` — 150 lines, reactive state
- [ ] `actions.rs` — 200 lines, event handlers
- [ ] Integration tests — 300 lines

### M4 Mac Cutover (TODO)
- [ ] `.udl` FFI definitions — 100 lines
- [ ] Generate Swift bindings — 1 command
- [ ] `Bridge.swift` complete — 300 lines
- [ ] Update `FleetSidebar.swift` to use bridge — 50 line changes
- [ ] Update `StatusBadge.swift` to use bridge — 30 line changes
- [ ] Update `DiffStatBadge.swift` to use bridge — 30 line changes
- [ ] Behavioral parity tests — 500 lines
- [ ] Before/after screenshot comparison — validation

### Screenshots (Final Proof)
- [ ] 25 Linux GPUI screenshots (5 surfaces × 5 fixtures) — real UI with data
- [ ] 25 Mac SwiftUI screenshots (same) — showing parity
- [ ] Save to `/Users/niclasfrey/screenshots/m3-m4-parity/`
- [ ] Generate parity report with embedded images

---

## Work Distribution (Realistic Estimate)

| Phase | Effort | Days | Status |
|-------|--------|------|--------|
| L4 Views (5 surfaces) | High | 2 | 🔄 TODO |
| L4 App Shell | Medium | 1 | 🔄 TODO |
| L4 Core Integration | Medium | 1 | 🔄 TODO |
| L4 Fixtures + Testing | Medium | 1.5 | 🔄 TODO |
| M4 UniFFI Setup | Medium | 1 | 🔄 TODO |
| M4 Bridge + Integration | High | 2 | 🔄 TODO |
| M4 Testing + Screenshots | Medium | 1 | 🔄 TODO |
| **Total** | | **9-10 days** | 🔄 |

---

## Success Criteria

### M3 Complete
- [ ] Linux GPUI app launches and shows UI
- [ ] All 5 surfaces render correctly with tokens.json colors
- [ ] All 5 fixtures load and display
- [ ] Sidebar navigation works (select session, search, collapse)
- [ ] Session view displays terminal with correct font/palette
- [ ] Create-session modal works (form submission, validation)
- [ ] Status badges show correct colors and animations
- [ ] Diff badges poll every 8 seconds
- [ ] Keyboard shortcuts work (arrows, Enter, Escape, Ctrl+N)
- [ ] 25 real Linux screenshots captured, showing complete UI

### M4 Complete
- [ ] Mac app still builds with `make build`
- [ ] Mac app links Rust core via UniFFI
- [ ] All behavioral parity tests pass (old Swift vs new Rust)
- [ ] Before/after screenshots are pixel-identical
- [ ] No visual regressions introduced
- [ ] 25 Mac screenshots captured, showing identical UI to Linux
- [ ] Dock badge updates correctly from Rust core
- [ ] No performance regression

### Both Complete
- [ ] Linux MVP is fully functional (all features working)
- [ ] Mac app cut over to Rust core (behavior delegated)
- [ ] 50 real screenshot pairs in `/Users/niclasfrey/screenshots/m3-m4-parity/`
- [ ] Parity report shows identical UI across platforms
- [ ] All commits pushed to `flotilla/rust-core-implementation-f7fcfdc6`

---

## Git Commit Strategy

Each major phase gets its own commit:

```
L4a: Implement GPUI core views (sidebar, session, create, badges)
L4b: Implement GPUI app shell and state management
L4c: Integrate Rust core with GPUI views
L4d: Add fixture loading and environment-based switching
L4e: Polish keyboard navigation and accessibility
L4f: Testing and bug fixes
M4a: Set up UniFFI interface definitions
M4b: Implement Mac bridge services and SwiftUI integration
M4c: Add behavioral parity tests
M4d: Capture and validate before/after screenshots
M4e: Final testing and cleanup
```

---

## Post-M3/M4

**Linux MVP will be:**
- ✅ Fully functional (all surfaces, all features)
- ✅ Visually identical to Mac (design tokens synchronized)
- ✅ Backed by shared Rust core (no behavior duplication)
- ✅ Ready for user testing and iteration

**Mac app will be:**
- ✅ Using Rust core for behavior (via UniFFI bridge)
- ✅ Identical rendering to Linux (same tokens, specs)
- ✅ Ready to deprecate old Swift presentation logic

**Next phases (not in scope):**
- L5: Terminal parity testing (GPUI terminal ↔ SwiftTerm)
- L6: Advanced features (search history, filters, etc.)
- L7: Performance optimization and polish
