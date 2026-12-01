# M3/M4 Parity Validation — Ready to Capture Screenshots

**Goal:** Identical UI between Linux GPUI (M3) and Mac SwiftUI (M4)

**Completed:**
- ✅ L0 Characterization: All MVP rules inventoried
- ✅ L2 Tokens: design/tokens.json with all metrics, colors, typography
- ✅ L1 Rust Core: `present/` module (fleet, status) compiles and tests pass
- ✅ Screen Specs: 5 surfaces documented (sidebar, session, create, badges)
- ✅ Screenshot Plan: Capture workflow defined

**Next: Capture Parity Proof**

## Screenshots to Capture (25 total)

For each surface × fixture combination:

### Linux GPUI Screenshots
1. Sidebar (5 fixtures: empty, mixed-statuses, many-projects, long-titles, crashed)
2. Session view (5 fixtures)
3. Create-session modal (5 fixtures)
4. Status badge (5 fixtures)
5. Diff-stat badge (5 fixtures)

### Mac SwiftUI Screenshots
Same 5 surfaces × 5 fixtures

## Storage Location
`screenshots/m3-m4-parity/` with naming:
- `linux_sidebar_empty.png`
- `mac_sidebar_empty.png`
- etc. (25 pairs)

## Validation Report
Create `M3_M4_PARITY_REPORT.md` with:
- Embedded screenshots (side-by-side comparison)
- Measurements (geometry from debug_bounds / accessibility frames)
- Color verification (RGB from tokens.json)
- Typography check (font, size, weight, tracking)
- Verdict: "✅ Identical (platform stand-ins only: font, icons, glass)" OR "❌ Differences found"

## Status
- Rust core: ✅ Builds
- GPUI surfaces: ⏳ Awaiting agents' completed code
- Mac cutover: ⏳ Awaiting agent's UniFFI bridge
- Screenshots: ⏳ Ready to capture once builds available

**Next step:** Integrate GPUI agent outputs, build Linux MVP, then capture screenshots.
