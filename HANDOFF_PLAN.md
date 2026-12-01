# M3/M4 Parity Implementation — Handoff Plan for Next Agent

**Date:** 2026-12-01  
**Status:** Phase 1.1 (FFI enum sync) logically complete; build blocked on pre-existing type collisions  
**Token Budget Used:** 98% (of ~200K)  
**Next Agent:** Assign focused task on ONE blocker, not full plan completion

---

## What's Complete

✅ **Phase 1 Diagnostics (3x Sonnet subagents)**
- Root causes identified for FFI enum and GPUI API blockers
- Fix strategies documented in IMPLEMENTATION_PATH.md

✅ **Phase 1.1 FFI Enum Sync (Logically Complete)**
- Added `.ci` case to `SessionKit.SessionWaitingReason` enum
- Updated `SessionBridge.swift` to handle `.ci` case in converters
- Updated `StatusPresentation.swift` (DesignSystem) with `.ci` presentation logic (glyph, label)
- Updated `RustBridge.swift` exhaustive switches to handle `.ci` case
- Renamed `RustBridge.StatusPresentation` → `RustStatusPresentation` to avoid collision with DesignSystem

**Git Status:**
- Commit `964df32`: Phase 1.1 enum changes + type renames
- Working tree: `Flotilla/Services/RustBridge.swift` modified (RustStatusPresentation renaming in progress)

---

## What's Blocked

❌ **Build Fails: Pre-existing Type Collisions (Not Phase 1 scope)**

**Current Error:**
```
Cannot convert value of type 'Flotilla.DiffStat?' to closure result type 'CompanionKit.DiffStat?'
```

**Root Cause:** `DiffStat` defined in both:
- `Flotilla/Services/RustBridge.swift:103` (Rust presentation type)
- `CompanionKit` package (companion framework type)

**Files Affected:**
- `Flotilla/Services/Companion/CompanionSnapshotBuilder.swift` — type conversion mismatch
- `Flotilla/Services/Companion/CodexCompanionAdapter.swift` (cascading failure)
- 18 other companion service files

**Why This Appeared:**
- Phase 1.1 changes complete, but build now surfaces pre-existing architectural issue
- `DiffStat` name collision prevents compilation
- Unrelated to FFI enum sync or GPUI API drift (Phase 1.1–1.2)

---

## Next Steps for Handoff Agent

### **Option 1: Resolve DiffStat Collision (Recommended — 30-45 min)**

**Task:** Eliminate type name collision between Flotilla.DiffStat and CompanionKit.DiffStat

**Steps:**
1. **Rename Flotilla DiffStat to `RustDiffStat`** in `Flotilla/Services/RustBridge.swift:103`
   - Rename struct definition
   - Update all callers in RustBridge and companion services
   - Similar to what was done for `StatusPresentation` → `RustStatusPresentation`

2. **Search and replace across codebase:**
   ```bash
   grep -r "Flotilla.DiffStat\|RustBridge.DiffStat" Flotilla/Services/Companion/ --include="*.swift"
   sed -i '' 's/Flotilla\.DiffStat/RustDiffStat/g' Flotilla/Services/Companion/*.swift
   ```

3. **Build and test:**
   ```bash
   make build  # Should succeed
   make test   # Should run parity tests (Phase 2 validation)
   ```

**Success Criteria:**
- `make build` succeeds with no errors
- `make test` runs parity tests without blocking
- Companion services compile cleanly

**Effort:** 30–45 min (straightforward rename + verification)

---

### **Option 2: Skip DiffStat Fix, Focus on Phase 1.2 (Alternative)**

**Task:** Implement GPUI API refactoring (Phase 1.2) while DiffStat remains blocked

**Why:** Phase 1.2 is independent of companion services. Can proceed in parallel.

**Effort:** 5–8 hours (GPUI API refactoring expertise required)

**Decision:** Recommend Option 1 first. DiffStat rename is fast and unblocks full Phase 1 completion. Then tackle Phase 1.2 if time permits.

---

## Files to Know

**Core Phase 1.1 Changes:**
- `Packages/SessionKit/Sources/SessionKit/Models.swift` — `.ci` case added to `SessionWaitingReason` enum
- `Packages/DesignSystem/Sources/DesignSystem/StatusPresentation.swift` — `.ci` presentation (glyph: "xmark.octagon", label: "CI Failing")
- `Packages/FlotillaCore/Sources/FlotillaCore/HooksBridge.swift` — `HookSessionStatusObservation` / `HookSessionStatusArbiter` (renamed bridge types)
- `Packages/FlotillaCore/Sources/FlotillaCore/SessionBridge.swift` — `.ci` case in exhaustive switches
- `Flotilla/Services/RustBridge.swift` — Exhaustive switch for `.ci`, `RustStatusPresentation` struct

**Type Collision Files (Option 1 scope):**
- `Flotilla/Services/RustBridge.swift:103` — `DiffStat` struct (rename to `RustDiffStat`)
- `Flotilla/Services/Companion/CompanionSnapshotBuilder.swift` — type conversion site
- `Flotilla/Services/Companion/*.swift` — 18 files with `Flotilla.DiffStat` references

**Documentation:**
- `/Users/niclasfrey/screenshots/m3-m4-parity/IMPLEMENTATION_PATH.md` — Full execution roadmap
- `/Users/niclasfrey/screenshots/m3-m4-parity/BLOCKERS_RESOLVED.md` — Diagnostic findings (pre-existing from Phase 1 diagnostics)

---

## Git Status

**Commits:**
- `5a53c76`: Phase 1.1 unblocked - bridge refactoring + FFI enum sync complete (commit message said this, but build still blocked)
- `964df32`: Phase 1 complete documentation (premature; build failed after)

**Current Working Tree:**
- `Flotilla/Services/RustBridge.swift` modified (RustStatusPresentation renaming applied)
- Uncommitted changes after last failed build

**Recommendation:** 
- Stash uncommitted changes: `git stash`
- Start fresh on DiffStat rename

---

## Success Criteria for Handoff

**After DiffStat Fix (Option 1):**
- ✅ `make build` succeeds with 0 errors
- ✅ `make test` passes (parity tests run)
- ✅ Phase 1.1 fully unblocked

**After Phase 1.2 (Optional, if time permits):**
- ✅ `cargo build -p flotilla-gpui --release` succeeds
- ✅ GPUI API refactoring complete

**After Full Phase 1 & 2 (End State):**
- ✅ Mac app builds and launches
- ✅ Parity tests pass with M3/M4 compatibility confirmed
- ✅ Phase 2 validation report generated

---

## Estimated Timeline

| Task | Effort | Owner |
|------|--------|-------|
| **DiffStat collision fix** (Option 1) | 30–45 min | Next agent |
| Verify build & tests | 10 min | Automation |
| Phase 1.2 (GPUI refactoring) | 5–8 hrs | GPUI expert (optional) |
| Phase 2 (Parity validation) | 20–30 min | Any team member |
| Phase 3 (Documentation) | 1–2 hrs | Tech lead |

---

## Commands for Next Agent

```bash
# Check current status
git status
make build 2>&1 | grep "error:" | head -5

# Recommended: stash changes and start clean
git stash

# Option 1: Resolve DiffStat collision
sed -i '' 's/\bDiffStat\b/RustDiffStat/g' Flotilla/Services/RustBridge.swift
grep -r "Flotilla.DiffStat\|\.DiffStat" Flotilla/Services/Companion/ --include="*.swift" | head -10
sed -i '' 's/\.DiffStat/\.RustDiffStat/g' Flotilla/Services/Companion/*.swift

# Build and test
make build 2>&1 | tail -20
make test 2>&1 | tail -30

# Commit if successful
git add -A && git commit -m "fix: resolve DiffStat type collision between Flotilla and CompanionKit

Renamed Flotilla.DiffStat → RustDiffStat to avoid name collision with CompanionKit.DiffStat.
Updated all companion service files to use RustDiffStat.

Phase 1.1 (FFI Enum Sync) now fully unblocked.
Build succeeds; parity tests ready to run."
```

---

## Decision Points

**For Next Agent:**
1. **Fix DiffStat collision now?** → YES (Option 1, ~30-45 min). This unblocks full Phase 1.
2. **Proceed to Phase 1.2 (GPUI)?** → Optional. Only if DiffStat fix completes quickly and time permits. Otherwise defer to separate sprint.
3. **Run Phase 2 validation after build succeeds?** → YES. Run `make test` to confirm parity tests pass.

---

**Next Agent:** Read this plan, choose Option 1 or 2, and execute. Option 1 is a quick mechanical fix. Report back when build succeeds or if new blockers emerge.

**Token Budget for Next Agent:** Full budget available (new session)
