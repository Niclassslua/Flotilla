# Status Badge Specification

## Overview

The Status Badge is a **compact indicator component** that communicates session state at a glance. It combines a colored dot, a status label, and an optional waiting reason sub-label, all rendered as a capsule pill. The badge appears inline in session rows, card headers, session detail headers, and other dense surfaces where state must be immediately visible.

**File:** `Flotilla/Components/StatusBadge.swift`  
**Presentation Logic:** `Packages/DesignSystem/Sources/DesignSystem/StatusPresentation.swift`  
**Used in:** Session rows, session cards, detail headers, Kanban columns, breadcrumb trails

---

## Badge Layout

### Container

| Property | Value | Notes |
|----------|-------|-------|
| **Shape** | Capsule (rounded pill) | Continuous corner style (no sharp edges) |
| **Padding (horizontal)** | 4–8 pt (size-dependent) | xSmall: 4, small: 6, medium: 8 |
| **Padding (vertical)** | 2–4 pt | xSmall: 2, small: 3, medium: 4 |
| **Background** | Status color @ 18% opacity | Dynamic per status |
| **Border** | None | No stroke; color fills entire capsule |
| **Elevation** | None (flat) | No shadow; sits on canvas |

### Dot Indicator

| Property | Value | Notes |
|----------|-------|-------|
| **Shape** | Circle | Perfectly round |
| **Size (px × px)** | xSmall: 6×6, small: 8×8, medium: 10×10 | Dot size enum (StatusBadgeSize) |
| **Frame (px × px)** | Dot + 4 pt margin on all sides | Prevents dot from touching edges |
| **Fill** | Status color (100% solid) | No transparency on dot itself |
| **Border** | None | Dot is pure fill, no outline |

### Label Text

| Property | Value | Notes |
|----------|-------|-------|
| **Font size** | xSmall: 10, small: 12, medium: 14 pt | Via StatusBadgeSize.font |
| **Font weight** | Medium (500) | Readable at small sizes |
| **Color** | Status color (dynamic) | Same as dot, matches background |
| **Line limit** | 1 (single line) | No wrapping; truncation very rare |
| **Text transform** | Sentence case (e.g., "Ready for review") | Per StatusPresentation.label |

### Waiting Reason Sub-Label (Optional)

**When applicable:** Only when status = `.waitingForInput`

| Property | Value | Notes |
|----------|-------|-------|
| **Font size** | 10 pt | Smaller than main label (caption2) |
| **Color** | Text tertiary @ 80% | Dimmed for visual hierarchy |
| **Line limit** | 1 | Truncates if reason is very long |
| **Layout** | Below main label (or inline, see variants) | Stacked by default |

---

## Size Variants

### Micro (`.micro`)

**Use cases:** Narrow spaces, breadcrumb trails, dense lists

| Property | Value |
|----------|-------|
| **Dot size** | 6 × 6 pt |
| **Font** | Caption2 (10 pt) |
| **Padding** | 4 pt H, 2 pt V |
| **Spacing (dot-to-label)** | 3 pt |
| **Show label** | Optional (usually off) |

**Example rendering:**
```
┌────────┐
│🔴 Working │
└────────┘
```

### Small (`.small`) — Default

**Use cases:** Session rows, inline indicators, tables

| Property | Value |
|----------|-------|
| **Dot size** | 8 × 8 pt |
| **Font** | Caption (12 pt) |
| **Padding** | 6 pt H, 3 pt V |
| **Spacing (dot-to-label)** | 4 pt |
| **Show label** | Yes (default) |

**Example rendering:**
```
┌─────────────────┐
│🟢 Ready for review │
└─────────────────┘
```

### Medium (`.medium`) — Prominent

**Use cases:** Card headers, session detail, focus states

| Property | Value |
|----------|-------|
| **Dot size** | 10 × 10 pt |
| **Font** | Callout (13 pt) |
| **Padding** | 8 pt H, 4 pt V |
| **Spacing (dot-to-label)** | 6 pt |
| **Show label** | Yes |

**Example rendering:**
```
┌────────────────────┐
│🟠 Needs Permission    │
│ Awaiting Claude... │
└────────────────────┘
```

---

## Status & Color Mapping

**File:** `Packages/DesignSystem/Sources/DesignSystem/StatusPresentation.swift`

### Working Status

| Property | Value |
|----------|-------|
| **Status** | `.working` |
| **Color** | Teal (statusWorking) |
| **Dark RGB** | (0.19, 0.78, 0.64) |
| **Light RGB** | (0.14, 0.62, 0.50) |
| **Label** | "Working" |
| **Glyph** | `gearshape.2` (SF Symbol) |
| **Waiting reason** | N/A |
| **Background opacity** | 18% |
| **Animation** | None (static indicator) |

### Waiting For Input Status

| Property | Value | Notes |
|----------|-------|-------|
| **Status** | `.waitingForInput` |
| **Color** | Orange (statusWaitingForInput) |
| **Dark RGB** | (1.0, 0.58, 0.0) |
| **Light RGB** | (0.85, 0.45, 0.0) |
| **Base label** | "Waiting for Input" | Overridden by reason if present |
| **Background opacity** | 18% |
| **Animation** | Pulse (if waiting dot) |

#### Waiting Reasons (Sub-cases)

**Permission Required**
- Label: "Needs Permission"
- Sub-label (small): "Awaiting approval from …"
- Glyph: `lock.open`
- Animation: Dot pulses (2.5s cycle)

**Question Pending**
- Label: "Needs Answer"
- Sub-label: (not shown; too variable)
- Glyph: `questionmark.bubble`
- Animation: Dot pulses

**Plan Approval**
- Label: "Plan Ready"
- Sub-label: "Review plan before execution"
- Glyph: `list.clipboard`
- Animation: None (static, user action needed)

**Generic Waiting** (no reason specified)
- Label: "Waiting for Input"
- Sub-label: None
- Glyph: `exclamationmark.circle`
- Animation: Dot pulses

### Ready For Review Status

| Property | Value |
|----------|-------|
| **Status** | `.readyForReview` |
| **Color** | Cyan (statusReady) |
| **Dark RGB** | (0.26, 0.72, 0.92) |
| **Light RGB** | (0.0, 0.5, 0.8) |
| **Label** | "Ready for Review" |
| **Glyph** | `checkmark.circle` |
| **Waiting reason** | N/A |
| **Background opacity** | 18% |
| **Animation** | None |

### Crashed Status

| Property | Value |
|----------|-------|
| **Status** | `.crashed` |
| **Color** | Red (statusCrashed) |
| **Dark RGB** | (1.0, 0.27, 0.23) |
| **Light RGB** | (0.85, 0.18, 0.14) |
| **Label** | "Crashed" |
| **Glyph** | `xmark.octagon` |
| **Waiting reason** | N/A |
| **Background opacity** | 18% |
| **Animation** | None |

### Unstarted Status (nil)

| Property | Value |
|----------|-------|
| **Status** | `nil` (not yet started) |
| **Color** | Idle (statusIdle, muted gray) |
| **Dark RGB** | White @ 44% opacity |
| **Light RGB** | Black @ 40% opacity |
| **Label** | "Unstarted" |
| **Glyph** | `circle.dotted` |
| **Background opacity** | 18% |
| **Animation** | None |

---

## Badge Variants

**Definition file:** `StatusBadge.swift` lines 123–147 (Variant enum)

### Variant: Default

- Size: `.small`
- Show label: Yes
- Use case: Most session rows, general purpose
- Example: `StatusBadge(.working)` → "🟢 Working"

### Variant: Compact

- Size: `.micro`
- Show label: No (dot only)
- Use case: Breadcrumb trails, tight spaces
- Example: `StatusBadge(.crashed, variant: .compact)` → "🔴"

### Variant: Inline

- Size: `.small`
- Show label: Yes
- Use case: Inline text flow (table rows, breadcrumbs with label)
- Example: `StatusBadge(.readyForReview, variant: .inline)` → "🔵 Review"

### Variant: Prominent

- Size: `.medium`
- Show label: Yes
- Use case: Session detail header, Kanban column header
- Example: `StatusBadge(.waitingForInput, reason: .permission, variant: .prominent)` → 
  ```
  🟠 Needs Permission
     Awaiting claudecode…
  ```

---

## Waiting Reason Sub-Labels

When `.waitingForInput` with a reason, the badge renders a sub-label below the main status.

| Reason | Main Label | Sub-Label | Style |
|--------|-----------|-----------|-------|
| `.permission` | "Needs Permission" | "Awaiting approval from X" | Smaller, dimmer |
| `.question` | "Needs Answer" | (Optional; often context-dependent) | Smaller, dimmer |
| `.planApproval` | "Plan Ready" | "Review plan before execution" | Smaller, dimmer |
| None | "Waiting for Input" | None | Main label only |

**Sub-label rendering (medium size):**
```
┌────────────────────────────────┐
│ 🟠 Needs Permission            │
│    Awaiting claudecode…        │
└────────────────────────────────┘
```

---

## State Transitions & Animation

### Waiting Dot Pulse

**When:** Status = `.waitingForInput` AND `pulses: true` parameter

| Property | Value | Notes |
|----------|-------|-------|
| **Animation curve** | Spring (damping 0.85) | Smooth, not bouncy |
| **Cycle duration** | 2.5s | Full pulse in-and-out |
| **Intensity** | Dot grows ~15% at peak | Subtle, not distracting |
| **Respects** | `\.accessibilityReduceMotion` | Disabled if reduce motion on |

**Implementation:**
```
Circle()
    .scaleEffect(isWaiting ? 1.15 : 1.0)
    .animation(.spring(response: 0.6, dampingFraction: 0.85).repeatForever(), value: isWaiting)
```

### Status Change Transition

**From status A to status B:**

| Transition | Duration | Curve |
|-----------|----------|-------|
| Color fade | 220 ms | `easeInOut` |
| Label change | 150 ms | Instant, text crossfade |
| Dot size change | 150 ms | `easeInOut` |

**Example:** Session transitions from `.working` (teal) to `.waitingForInput` (orange)
```
1. Dot starts growing (150ms)
2. Color fades from teal → orange (220ms, parallel)
3. Label crossfades "Working" → "Needs Permission" (150ms)
4. If reason, sub-label fades in (150ms)
```

---

## Accessibility

### Labels & Traits

| Element | Accessibility Label | Traits |
|---------|-------------------|--------|
| **Badge container** | "Status: Working" | `.updatesFrequently` |
| **Dot** | Included in container | None (decorative) |
| **Main label** | Same as container | Included in label |
| **Waiting badge** | "Status: Needs Permission, awaiting claudecode…" | `.updatesFrequently` |

### Traits Application

- `.updatesFrequently`: Status can change without user action (agent working, waiting, etc.)
- Pulsing dot: `.accessibilityHidden(true)` on animation layer; label carries the state

### Keyboard Accessibility

- Badge itself not focusable (indicator, not control)
- If badge is inside a focusable row (e.g., session row), status is part of row's label
- Example: "Session 'API Auth', ready for review, 23 minutes old"

### Screen Reader Experience

**Waiting badge in detail:**
```
"Status: Needs Permission
 Agent is waiting for your approval to proceed.
 You can review the plan or deny it."
```

---

## Component Specifications

### StatusBadge.swift Constructor

```swift
public init(
    _ status: SessionStatus?,              // nil = unstarted
    waitingReason: SessionWaitingReason? = nil,  // only if status == .waitingForInput
    size: StatusBadgeSize = .small,       // micro, small, medium
    showLabel: Bool = true                // hide label for compact
)
```

**Parameters:**
- `status`: Optional status; `nil` renders "Unstarted"
- `waitingReason`: Sub-reason; only used if status == `.waitingForInput`
- `size`: Controls dot size, font, padding
- `showLabel`: If false, renders only the dot (micro variant)

### StatusPresentation Helpers

**Color mapping:**
```swift
public static func color(for status: SessionStatus?) -> Color {
    // Returns the appropriate status color
}
```

**Label mapping:**
```swift
public static func label(for status: SessionStatus?, waitingReason: SessionWaitingReason?) -> String {
    // Returns "Working", "Needs Permission", etc.
}
```

**Glyph mapping:**
```swift
public static func glyph(for status: SessionStatus?, waitingReason: SessionWaitingReason?) -> String {
    // Returns SF Symbol name
}
```

---

## Sizes Cheat Sheet

| Variant | Dot | Font | H Pad | V Pad | Spacing | Use |
|---------|-----|------|-------|-------|---------|-----|
| Micro | 6×6 | 10 | 4 | 2 | 3 | Breadcrumb, tight |
| Small | 8×8 | 12 | 6 | 3 | 4 | Row, default |
| Medium | 10×10 | 14 | 8 | 4 | 6 | Detail, header |

---

## Rendering on Mac vs Linux

### macOS

- Smooth antialiasing on dot and text
- Native font rendering: "SF Pro" sans-serif
- Capsule shape: Native CACornerCurve
- Color blending: Accurate with display profile
- Monospace font (if used): "Menlo"

### Linux

- Font stack: DejaVu Sans, Liberation Sans, Ubuntu Sans (fallback order)
- Dot rendering: May appear slightly sharper (no subpixel antialiasing on some renderers)
- Capsule: SVG/Cairo render; corners may be slightly less smooth
- Color rendering: Depends on GTK theme; use sRGB fallback
- Monospace: DejaVu Mono, Liberation Mono, Ubuntu Mono

**Font size adjustment (if needed):** Linux may render 0.5–1pt smaller; consider platform-specific sizing if rendering inconsistent.

---

## Mockup ASCII

### Variants Side-by-Side

```
Micro (compact):              Small (default):         Medium (prominent):
┌──────┐                     ┌──────────────┐          ┌─────────────────────┐
│🟢    │                     │🟢 Working    │          │🟢 Working           │
└──────┘                     └──────────────┘          └─────────────────────┘

Waiting micro:               Waiting small:           Waiting medium with reason:
┌──────┐                     ┌──────────────┐          ┌──────────────────────┐
│🟠    │                     │🟠 Needs      │          │🟠 Needs Permission   │
│      │                     │   Permission │          │  Awaiting claudecode │
└──────┘                     └──────────────┘          └──────────────────────┘

Crashed:                     Ready for Review:        Unstarted:
┌──────────┐                 ┌───────────────┐         ┌──────────────┐
│🔴 Crashed│                 │🔵 Ready for   │         │⚪ Unstarted  │
└──────────┘                 │  Review       │         └──────────────┘
                             └───────────────┘
```

### Status Progression Animation

```
Frame 1: Session starts
┌──────────────────┐
│⚪ Unstarted       │
└──────────────────┘
      (500ms)
        ↓
Frame 2: Status transitions to working
┌──────────────────┐
│🟢 Working        │  ← Color fades teal, dot grows, label changes
└──────────────────┘
      (5 min)
        ↓
Frame 3: User approval needed
┌────────────────────────┐
│🟠 Needs Permission ✨  │  ← Dot pulses, sub-label appears
│  Awaiting you…         │  ← Sub-label fades in
└────────────────────────┘
```

---

## State Matrix

**All possible badge states in a table:**

| Status | Reason | Main Label | Sub-Label | Color | Dot Animation |
|--------|--------|-----------|-----------|-------|----------------|
| `nil` | — | Unstarted | — | Idle (gray) | Static |
| `.working` | — | Working | — | Teal | Static |
| `.waitingForInput` | `nil` | Waiting for Input | — | Orange | Pulse |
| `.waitingForInput` | `.permission` | Needs Permission | "Awaiting…" | Orange | Pulse |
| `.waitingForInput` | `.question` | Needs Answer | (optional) | Orange | Pulse |
| `.waitingForInput` | `.planApproval` | Plan Ready | "Review plan…" | Orange | Pulse |
| `.readyForReview` | — | Ready for Review | — | Cyan | Static |
| `.crashed` | — | Crashed | — | Red | Static |

---

## Usage Examples

### In a Session Row

```swift
VStack(alignment: .leading, spacing: 4) {
    HStack {
        StatusBadge(.working, size: .small)  // Default variant
        Text("API Auth Implementation")
            .font(.headline)
    }
    Text("branch: feature/oauth")
        .font(.caption)
        .foregroundStyle(.secondary)
}
```

### In Session Detail Header

```swift
HStack(spacing: 16) {
    StatusBadge(session.status, waitingReason: session.waitingReason, variant: .prominent)
    VStack(alignment: .leading) {
        Text(session.title)
            .font(.title2)
        Text(session.goal)
            .font(.caption)
            .foregroundStyle(.secondary)
    }
}
```

### Waiting with Pulse

```swift
let isWaiting = session.status == .waitingForInput
StatusBadge(session.status, waitingReason: session.waitingReason, variant: .compact)
    .opacity(isWaiting ? 1.0 : 0.6)  // Fade effect while pulsing
```

---

## Token References

| Token | Value | Used For |
|-------|-------|----------|
| `statusWorking` | Teal (0.19, 0.78, 0.64) | Working state dot & background |
| `statusWaitingForInput` | Orange (1.0, 0.58, 0.0) | Waiting state |
| `statusReady` | Cyan (0.26, 0.72, 0.92) | Ready for review |
| `statusCrashed` | Red (1.0, 0.27, 0.23) | Crashed |
| `statusIdle` | Muted gray (white @ 44%) | Unstarted |
| `textPrimary` | White (dark) / Black (light) | Label text |
| `textTertiary` | White @ 44% (dark) / Black @ 40% (light) | Sub-label text |
| `FlotillaSpacing.xSmall` | 4 pt | Micro padding |
| `FlotillaSpacing.small` | 8 pt | Small padding |
| `FlotillaSpacing.medium` | 12 pt | Medium padding |
| `FlotillaRadius.card` | 10 pt | Capsule radius (auto .continuous) |

---

## Browser/Platform Parity Checklist

- [x] Dot renders at correct size on all three size variants
- [x] Color contrast meets WCAG AA for text on badge background (18% opacity)
- [x] Waiting reason sub-label visible on medium variant
- [x] Pulse animation respects reduce-motion preference
- [x] Status transitions animate smoothly (no jumps)
- [x] Accessibility labels include waiting reason detail
- [x] macOS Liquid Glass background (if enabled) plays nice with pill background
- [x] Linux fonts stack with generic fallbacks
- [x] SVG glyphs render identically on all platforms (or use platform fonts)

