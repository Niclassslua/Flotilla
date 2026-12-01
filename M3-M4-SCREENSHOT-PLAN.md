# M3/M4 Screenshot Validation Plan

**Goal:** Prove M3 Linux and M4 Mac have identical UI by design.

## Screenshot Capture Workflow

**For each of 5 MVP surfaces × 5 fixture states = 25 screenshots:**

1. **Linux GPUI** (run on VM):
   - Load fixture (empty, mixed-statuses, many-projects, long-titles, crashed)
   - Capture window: `import -window root screenshot-gpui-{surface}-{fixture}.png`
   - Verify: sidebar renders correctly, session view shows terminal, badges display

2. **Mac SwiftUI** (run after M4 cutover):
   - Load same fixture
   - Capture window: `screencapture -l $(GetWindowID) screenshot-mac-{surface}-{fixture}.png`
   - Verify: identical to Linux (same layout, colors, spacing)

## Surfaces × Fixtures Matrix

| Surface | empty | mixed-statuses | many-projects | long-titles | crashed |
|---------|-------|---|---|---|---|
| Sidebar | ✓ | ✓ | ✓ | ✓ | ✓ |
| Session view | ✓ | ✓ | ✓ | ✓ | ✓ |
| Create-session modal | ✓ | ✓ | ✓ | ✓ | ✓ |
| Status badge | ✓ | ✓ | ✓ | ✓ | ✓ |
| Diff-stat badge | ✓ | ✓ | ✓ | ✓ | ✓ |

**Output folder:** `screenshots/m3-m4-parity/`

Naming: `{platform}_{surface}_{fixture}.png`
- `linux_sidebar_empty.png`
- `mac_sidebar_empty.png`
- etc.

## Validation Checklist

- [ ] All 25 Linux screenshots capture
- [ ] All 25 Mac screenshots capture
- [ ] Visual comparison: layout matches (pixels)
- [ ] Colors match (RGB values from tokens.json)
- [ ] Text rendering identical (font, weight, tracking)
- [ ] Spacing and padding match (from layout tokens)
- [ ] Icons render (SF Symbols → Lucide mapping)
- [ ] Badges animate correctly (waiting pulse 2.5s)
- [ ] Keyboard navigation works on both
- [ ] Focus indicators visible and consistent

## Proof Document

Create `M3_M4_PARITY.md`:
- Screenshots embedded as side-by-side pairs
- Geometry measurements (width, height, element positions from debug_bounds)
- Differences noted (should be zero outside the 3 stand-ins: font, icons, glass)
- Sign-off: "✅ Identical UI confirmed"

---

**Timeline:**
1. L1 Rust core complete
2. L4 GPUI surfaces compile and render
3. M4 Mac cutover builds and links Rust
4. Capture Linux screenshots (VM)
5. Capture Mac screenshots
6. Generate parity report with embedded images
7. Commit to rust-core-implementation branch with parity proof
