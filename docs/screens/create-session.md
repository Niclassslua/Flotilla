# Create-Session Modal Specification

## Overview

The Create-Session modal is a **modal/overlay launcher** presented over the main workspace. It enables users to configure and launch a new session with custom settings for workspace, project, agent, model, effort, and mode. The modal uses a **three-tile design** with a goal field and attachments, optimized for keyboard navigation and fast interaction.

**File:** `Flotilla/Features/CreateSession/CreateSessionView.swift`  
**Design:** `Flotilla/Features/CreateSession/TilesDesign.swift`  
**Entry point:** Command palette, sidebar "New Session" button, `⌘N` global shortcut, or "Fix commit" issue action

---

## Modal Container

### Layout Dimensions

| Property | Value | Notes |
|----------|-------|-------|
| **Width** | 740 pt | Fixed (CreateSessionView.swift:70) |
| **Height** | Auto (content-driven) | Minimum ~540 pt with tiles; grows with attachments |
| **Padding** | 24 pt (horizontal top/bottom) | FlotillaSpacing.xLarge |
| **Corner Radius** | 16 pt | FlotillaRadius.modal |
| **Background** | Glass surface with scrim | Modal background opacity: variable (Liquid Glass on macOS 26) |
| **Elevation** | level3 shadow (10pt Y, 22pt blur, 0.16 opacity) | FlotillaElevation.level3 |

### Scrim

- Modal dismissal: Click outside the card; Escape key
- Scrim opacity: 0.4 (platform-adjusted)
- Keyboard trap: Tab cycles within modal; Tab at last control loops to first

---

## Content Regions

### 1. Goal Field (Top)

**Container:**
- Padding: 24 pt horizontal (xLarge), 24 pt top (xLarge), 8 pt bottom (small)
- Font size: 20 pt (larger than body, smaller than headline)
- Lines: 2 minimum (empty), 1–6 (with text or attachments)

**Field Behavior:**
- Placeholder text: *"What would you like the agent to do?"*
- Multi-line text editor (auto-wrap, no scrolling inside the field—grows vertically)
- Supports `⌥↩` for new line (explicitly shown in footer)
- `⌘V` pastes images as attachments (explicitly shown in footer)
- Respects pasteboard for `.string` and image formats
- Font weight: regular (14 pt baseline, 20 pt here)
- Text color: textPrimary
- Border: None (canvas background)
- Focus state: Slight background tint (surfaceElevated), no border glow
- Required for home composer (`.requiresGoal`), optional for modal
- Special: If text starts with `/plan `, mode auto-switches to `.plan` and prefix is hidden in display but kept in submission

**Validation:**
- Empty goal is allowed (modal use); required only on home
- Max length: No hard limit (practical ~500 chars)
- Emoji and links allowed (agent choice)

**Accessibility:**
- Label: "Session goal or objective"
- Identifier: `CreateSession.GoalField`
- Traits: `.updatesFrequently` (dynamic focus changes)

---

### 2. Attachment Strip (Optional)

**Container:**
- Padding: 24 pt horizontal (xLarge), 8 pt bottom (small)
- Visible only if attachments list is non-empty
- Thumbnail size: 48 × 48 pt (icons for PDFs/images; image thumbnails max 48 pt)
- Spacing between thumbs: 8 pt (FlotillaSpacing.small)

**Item States:**
- Each attachment shows an icon or preview with a remove (×) button
- Hover: Slight background highlight on remove button
- Delete: Click × or press Delete while focused
- Drag & drop files anywhere on modal to append

**Accessibility:**
- Each attachment labeled: `"Attachment: <filename>"`
- Remove button: "Remove <filename>"

---

### 3. Issue Linking Control (Optional)

**Container:**
- Full width, padding: 24 pt horizontal (xLarge), 16 pt bottom (large)
- Visible only when project has GitHub integration
- Button text: `"Link issue #…"` or `"Linked #<number>: <title>"` if issue already attached
- Button style: Chip (subtle background, text link color)

**Interaction:**
- Click to open popover picker
- Popover anchors to button with arrow pointing left (not covering form)
- Picker fetches GitHub issues for the project repository
- Selection applies issue body to goal field (prepended with issue context)
- Visible only if `ghService` is available and project has a repository

**Accessibility:**
- Label: "Link GitHub issue"
- Identifier: `CreateSession.IssueLinker`

---

### 4. Three Tiles (Center)

**Container Layout:**
- Horizontal stack, flex layout
- Spacing: 12 pt (FlotillaSpacing.medium) between tiles
- Padding: 16 pt horizontal (FlotillaSpacing.large)
- Each tile: Equal flex width; content top-aligned

**Tile Structure (All Three):**
- Background: Elevated surface at 45% opacity, 10 pt card radius
- Border: 0.5 pt separator hairline
- Padding inside tile: 14 pt (medium + 2)
- Title: "Workspace", "Agent", "Launch" (eyebrow)
  - Font: 11 pt, weight semibold, all-caps, text-tertiary
  - Spacing below: 12 pt (FlotillaSpacing.medium)

#### Tile 1: Workspace

**Content:**
- Large value field showing current project/workspace name or "General" (default)
- Chip picker button that opens a popover with project list
- Warnings (optional): If a "shared checkout" warning exists, show:
  - Icon: `exclamationmark.triangle.fill` (12 pt, warning color)
  - Label: "Shared checkout"
  - Font: 11 pt weight medium (caption2)
  - Color: warning (dynamic orange/gold)
  - Tooltip: Full warning message
- Isolation picker (checkbox or toggle for "Create new worktree" if applicable)
- Spacer fills remaining height

**Picker Popover:**
- Lists projects grouped: `[General] + [Recent projects] + [Bookmarked]`
- Search field at top
- Selection auto-closes popover
- Anchor: Bottom edge of chip

**Accessibility:**
- Identifier: `CreateSession.WorkspacePicker`
- Sub-items: `CreateSession.WorkspaceTile`

#### Tile 2: Agent

**Content:**
- Large value: Provider logo (20 × 20 pt icon) + agent name (14 pt semibold)
- Agent selector: Horizontal segmented picker showing all available agents (icons only, no labels)
- Model & effort controls below
  - Model: Chip picker showing current model (or agent default if none selected)
  - Effort: Chip picker or toggle showing reasoning effort level
  - If agent has fixed model/effort, those controls are hidden

**Provider Logo:**
- 20 pt square icon (from ProviderLogo component)
- Claude Code: Warm orange badge
- Codex CLI: Light icon
- OpenCode: OpenCode icon
- Antigravity: AGY icon
- Cursor Agent: Cursor icon

**Model Picker:**
- Shows `draft.model` or agent default
- Popover lists: Claude 3.5 Sonnet, Claude 3.5 Haiku, etc. (fetched from catalog)
- Tooltip shows token pricing if available

**Effort Picker:**
- Shows `draft.effort` (default: `.medium`)
- Chip states for each level: `.low`, `.medium`, `.high`, `.xhigh`, `.max`
- Hidden if agent does not support (e.g., OpenCode)
- Tooltip hints at speed/cost tradeoff

**Accessibility:**
- Identifier: `CreateSession.AgentTile`
- Sub: `CreateSession.AgentSelector`, `CreateSession.ModelPicker`, `CreateSession.EffortPicker`

#### Tile 3: Launch

**Content (Read-only Preview):**
- Branch/Directory indicator:
  - If worktree: Git branch icon (12 pt, status-ready color) + "New worktree"
  - Otherwise: Shipping box icon (12 pt, text-tertiary) + "Main checkout" or "Scratch folder"
- Directory/branch name (11 pt monospaced, text-secondary)
  - Truncated middle (…) if long
- Command line preview (11 pt monospaced, text-tertiary)
  - Format: `$ <agent-cli-command>`
  - Shows agent invocation with goal, model, effort, session ID
- Mode toggle (Act / Plan):
  - Two-button toggle
  - Act: Default, run immediately
  - Plan: Show reasoning tree first, ask for approval before execution
  - Animated between states

**Accessibility:**
- Identifier: `CreateSession.LaunchSummary`
- Summary: Narrate entire command and mode

---

## Form Field Specifications

### Title Field (Not Visible in Current Design)

The title field is omitted from L4 MVP (auto-generated or derived from goal); reserved for future detailed session naming.

### Project Picker

| Property | Value |
|----------|-------|
| **Type** | Chip button → popover picker |
| **Size** | 36 pt height (FlotillaControlHeight.medium) |
| **Padding** | 8 pt horizontal (small), 4 pt vertical |
| **Border radius** | 6 pt (control) |
| **Background (idle)** | Slight surface tint |
| **Background (hover)** | 8% overlay (hover opacity) |
| **Background (pressed)** | 12% overlay (press opacity) |
| **Text** | 14 pt regular, text-primary |
| **Focus ring** | 2 pt focus outline, 20% opacity |

**Defaults:**
- First available project (usually "General")
- Respects `createWorktreeByDefault` setting
- If projectChoice changes, any unsaved issue link is cleared

**Popover Content:**
- Project list with icons, names, path hints
- Search field for filtering
- One selection closes the popover
- Keyboard: Arrow keys navigate, Enter/Space selects, Escape closes

### Agent Picker

| Property | Value |
|----------|-------|
| **Type** | Segmented control (horizontal tabs) |
| **Segments** | Provider icons (20 × 20 pt each) |
| **Spacing** | 4 pt between segments |
| **Selection style** | Highlight background + accent border |
| **Keyboard** | Left/right arrows to cycle; Tab to skip entire picker |

**Filtering:**
- Shows only "available" agents
- If selected agent becomes unavailable, falls back to first available
- Availability controlled by `draft.availableAgents` (computed from licenses, CLI versions)

### Model Picker

| Property | Value |
|----------|-------|
| **Type** | Chip button → popover list |
| **Font** | 11 pt regular, monospaced (model slug) |
| **Height** | 28 pt (FlotillaControlHeight.small) |
| **Padding** | 6 pt horizontal |
| **Border radius** | 6 pt |
| **Hidden** | If agent does not support model override |

**Defaults:**
- Agent's default model (e.g., "claude-3-5-sonnet" for Claude Code)
- Popover fetches available models for selected agent
- Selection updates `draft.model`

### Effort Picker

| Property | Value |
|----------|-------|
| **Type** | Chip toggle or popover selector |
| **Options** | Low, Medium, High, XHigh, Max (if supported by agent) |
| **Font** | 12 pt regular |
| **Height** | 28 pt |
| **Visible** | Only if agent supports effort parameter |

**Defaults:**
- `.medium` (balanced speed/cost)
- Agent auto-selects on agent change (some agents have fixed effort)

### Mode Picker (Plan vs Act)

| Property | Value |
|----------|-------|
| **Type** | Two-button toggle |
| **Options** | "Act" (play), "Plan" (clipboard) |
| **Font** | 12 pt regular |
| **Height** | 28 pt |
| **Icons** | SF Symbol `"play"` (Act), `"list.clipboard"` (Plan) |

**Interaction:**
- Click to toggle between modes
- Keyboard: Space/Return to toggle while focused
- Animated transition between states

**Validation:**
- Plan mode auto-activates if goal starts with `/plan ` prefix
- Mode is remembered across form resets

---

## Bottom Row (Footer)

**Layout:**
- Horizontal stack, full width
- Padding: 24 pt horizontal (xLarge), 16 pt vertical (large)
- Background: Canvas, no elevation

**Keyboard Hints (Left):**
- Font: 10 pt (caption3), text-tertiary
- Text: `"⌥↩ new line  ·  ⌘V paste image  ·  ⌘↩ launch from any control"`
- Wraps on small screens

**Action Buttons (Right):**
- Cancel and Create buttons
- Spacing: 12 pt (medium)
- Cancel: Gray text, no background
- Create: Ocean accent color, solid background
  - Text: "Create Session"
  - Icon: Optional right-pointing triangle
  - Font: 14 pt weight semibold

**Button States:**

| State | Style |
|-------|-------|
| **Idle** | Cancel: text only; Create: ocean solid |
| **Hover** | Cancel: 8% overlay; Create: darker ocean |
| **Pressed** | Cancel: 12% overlay; Create: darkest ocean + press indent |
| **Disabled (validation fails)** | Create button gray, 40% opacity; non-interactive |
| **Loading (session creation)** | Spinner overlay on Create button, non-interactive |

**Keyboard Shortcuts:**
- Return/Enter: Create (if valid form)
- Escape: Dismiss modal
- `⌘↩`: Create from any field
- Tab: Cycle through focusable elements

**Accessibility:**
- Identifiers: `CreateSession.CancelButton`, `CreateSession.CreateButton`
- Traits: `.isButton`
- Label: "Cancel" / "Create session"

---

## Modal States & Transitions

### 1. Empty Form (Initial)

```
┌─────────────────────────────────────────────────────────────┐
│ [Goal field placeholder – 2 lines reserved]                 │
│                                                              │
│ [Link issue button – grayed if no GitHub]                   │
│                                                              │
│ ┌─────────────────┐ ┌─────────────────┐ ┌─────────────────┐ │
│ │ Workspace       │ │ Agent           │ │ Launch          │ │
│ │                 │ │                 │ │                 │ │
│ │ [General ▼]     │ │ [Claude ▼]      │ │ Main checkout   │ │
│ │                 │ │ Model: Sonnet   │ │ /main           │ │
│ │                 │ │ Effort: Medium  │ │ $ claude …      │ │
│ │                 │ │                 │ │ [Act | Plan]    │ │
│ └─────────────────┘ └─────────────────┘ └─────────────────┘ │
│                                                              │
│ ⌥↩… ·  ⌘V…  ·  ⌘↩…     [Cancel] [Create Session →]        │
└─────────────────────────────────────────────────────────────┘
```

### 2. Goal Populated

- Goal text renders in-field (wraps if multi-line)
- Attachments strip appears (if images pasted)
- All picker values remain at defaults or prior selections

### 3. Project Selected

- Workspace tile shows selected project name
- If project has issue integration, issue link button becomes interactive
- Worktree checkbox appears/disappears based on project support

### 4. Agent Selected

- Agent selector highlights chosen provider
- Model list updates to show available models for that agent
- Effort picker shows/hides based on agent capability
- Launch preview command updates

### 5. Focus States

**Goal field focused:**
- Light background tint (surfaceElevated at 20% opacity)
- Cursor visible, text editable

**Picker focused:**
- Chip shows outline (2 pt, 20% opacity focus color)
- Tab moves to next field

**Mode toggle focused:**
- Buttons show focus outline
- Space/Return toggles mode

### 6. Validation Error

**Goal validation (if required):**
- Empty goal shows inline banner below goal field:
  - Icon: `"exclamationmark.circle"` (danger color)
  - Text: "Goal or attachment required"
  - Font: 12 pt weight medium, danger color
- Create button disabled (grayed, non-interactive)
- Error disappears when goal is populated

**Project validation:**
- Project picker is always valid (defaults to General)

**Agent validation:**
- Agent is always valid (defaults to first available)

### 7. Loading State

**During session creation:**
- Overlay spinner centered on Create button
- Button text fades
- Modal remains visible (not dismissed yet)
- All fields disabled (gray, 40% opacity)
- Cancel button remains interactive (cancels creation task)

### 8. Creation Success

- Modal closes
- Session opens in grid/detail (if `opensSession: true`)
- Or returns to home (if `opensSession: false`)

### 9. Creation Failure

- Modal remains open
- Error banner appears below tiles:
  - Background: danger surface (red at 12% opacity)
  - Icon: `"xmark.circle"` (danger color)
  - Text: Error message (e.g., "Git worktree creation failed: …")
  - Dismiss: Auto-dismiss after 5s or click ×
- Create button re-enabled

---

## Token References

### Colors

| Element | Light Mode | Dark Mode | Token |
|---------|-----------|----------|-------|
| **Tile Background** | 245, 245, 250 @ 45% | 30, 30, 35 @ 45% | `surfaceElevated.opacity(0.45)` |
| **Tile Border** | 200, 200, 205 | 50, 50, 58 | `separator` hairline |
| **Button (Ocean)** | #0070F3 (dynamic) | #FF6B35 (dynamic) | `FlotillaColors.accent` |
| **Button (Hover)** | Darker ocean | Darker ocean | Accent at 90% |
| **Text Primary** | Black | White | `textPrimary` |
| **Text Secondary** | Black @ 68% | White @ 72% | `textSecondary` |
| **Text Tertiary** | Black @ 40% | White @ 44% | `textTertiary` |
| **Status Colors** | Per StatusPresentation | Per StatusPresentation | Various |
| **Warning** | 0.8, 0.6, 0 | 1.0, 0.8, 0 | `warning` |
| **Danger** | 0.85, 0.18, 0.14 | 1.0, 0.27, 0.23 | `danger` |

### Spacing

| Element | Value | Token |
|---------|-------|-------|
| **Modal padding** | 24 pt | `xLarge` |
| **Tile spacing** | 12 pt | `medium` |
| **Field spacing** | 8 pt | `small` |
| **Button spacing** | 12 pt | `medium` |
| **Attachment spacing** | 8 pt | `small` |

### Radii

| Element | Value | Token |
|---------|-------|-------|
| **Modal corner** | 16 pt | `modal` |
| **Tile corner** | 10 + 2 = 12 pt | `card + 2` |
| **Button/picker corner** | 6 pt | `control` |
| **Capsule (badges)** | Automatic | `.continuous` style |

### Typography

| Element | Size | Weight | Font |
|---------|------|--------|------|
| **Goal field** | 20 pt | Regular | System sans-serif |
| **Tile eyebrow** | 11 pt | Semibold | System, all-caps |
| **Field label** | 12 pt | Regular | System |
| **Field value** | 14 pt | Semibold | System |
| **Monospaced (branch/cmd)** | 11 pt | Regular | `.monospaced` |
| **Keyboard hints** | 10 pt | Regular | `caption3` |
| **Error text** | 12 pt | Medium | System |

### Shadows

| Element | Elevation |
|---------|-----------|
| **Modal** | level3: Y=10, blur=22, opacity=0.16 |
| **Tile** | None (flat, bordered only) |

### Motion

| Transition | Duration | Curve |
|-----------|----------|-------|
| **Mode toggle** | 220 ms | `easeInOut` |
| **Drop highlight** | 150 ms | `fast` curve |
| **Field focus** | 150 ms | Subtle fade |
| **Error banner appear** | 220 ms | Slide up + fade |

---

## Keyboard Navigation & Accessibility

### Tab Order

1. Goal field
2. Attachment remove buttons (if present)
3. Issue link button (if visible)
4. Workspace picker chip
5. Project list (if popover open)
6. Agent selector
7. Model picker
8. Effort picker
9. Mode toggle (Act | Plan)
10. Cancel button
11. Create button
12. Loop back to Goal field

### Keyboard Shortcuts

| Key | Action |
|-----|--------|
| `Escape` | Dismiss modal |
| `⌘N` | (Global) Open modal from anywhere |
| `⌘↩` | Create session (from any field) |
| `⌥↩` | New line in goal field |
| `⌘V` | Paste image into goal field |
| `Return` / `Enter` | Create (same as button click) |
| `Tab` | Next field |
| `Shift+Tab` | Previous field |
| `Space` / `Return` | Toggle mode picker |
| `↑` / `↓` | Navigate picker options |
| `↵` / `Space` | Select picker option |

### Accessibility Traits

| Element | Traits | Label |
|---------|--------|-------|
| **Goal field** | `.updatesFrequently` | "Session goal or objective" |
| **Issue link** | `.button` | "Link GitHub issue" |
| **Workspace picker** | `.button`, `.popup` | "Select workspace" |
| **Agent selector** | `.button`, `.updatesFrequently` | "Select agent" |
| **Model picker** | `.button` | "Select model" |
| **Effort picker** | `.button` | "Select reasoning effort" |
| **Mode toggle** | `.button` | "Act or Plan mode" |
| **Create button** | `.button`, `.keyboardFocus` | "Create session" |

### Focus Indicators

- 2 pt outline at 20% focus opacity
- Outline color: accent or separator (platform-dependent)
- Animation: Subtle fade-in/out (200 ms)

### Screen Reader Support

- All form fields have descriptive labels
- Error messages announced immediately
- Mode toggle announces current state: "Plan mode selected"
- Attachment list announces additions/removals

---

## Mac-Only & Linux Rendering Notes

### macOS Specific

- Liquid Glass effect: Applies to tile backgrounds (macOS 26+); falls back to opaque surface on older versions
- Font rendering: Uses system San Francisco font; monospaced text uses native system monospace
- Window chrome: Native AppKit sheet or SwiftUI overlay (currently overlay for dismiss-outside)
- Drag and drop: Accepts folders and images natively via NSPasteboard

### Linux Rendering

- Liquid Glass: Not available; falls back to opaque elevated surface
- Font stack: System sans-serif (usually DejaVu, Liberation, or Ubuntu); monospaced (DejaVu Mono, Courier New)
- Input method: GTK text editor for multi-line goal field
- Drag and drop: XDG MIME types for images and folders
- Tooltips: Native platform tooltips (GTK) with delay

### Font Rendering Differences

- **macOS:** Slight antialiasing difference for monospaced fonts (11 pt renders crisper)
- **Linux:** May appear slightly heavier due to default hinting; may need `-0.5 pt` size adjustment

---

## Field Coupling Rules

### Project Selection → Goal/Branch

When `projectChoice` changes:
1. If an issue is linked and belongs to a different project → **clear the issue link**
2. Clear any project-specific branch name prefix (if set)
3. Reset the worktree flag based on new project support

### Agent Selection → Model & Effort

When `draft.agent` changes:
1. Clear `draft.model` (reverts to agent default)
2. If agent supports effort → show picker; otherwise hide and set to agent default
3. Update command preview (Launch tile)

### Goal Text → Mode Auto-Sync

When `draft.goal` starts with `/plan `:
1. **Display:** Show goal without prefix (strip first 6 chars)
2. **Internal:** Keep prefix for submission (`effectiveGoal` strips it)
3. **Mode:** Auto-switch `initialMode` to `.plan`
4. User can manually switch back to Act; mode is NOT re-forced when goal updates

### Branch Prefix → Goal Coupling

When creating from `/plan` goal:
1. Auto-prefix branch name with `/plan-` if applicable
2. Example: Goal = "/plan implement X-auth" → Branch = `flotilla/plan-xauth-…`

---

## Error Handling & Edge Cases

### Validation Errors

| Condition | Error Message | Recoverable |
|-----------|---------------|-------------|
| Empty goal (required mode) | "Goal or attachment required" | Yes (enter goal) |
| Worktree creation fails | "Failed to create worktree: …" | Yes (choose main checkout) |
| Agent unavailable | "Agent no longer available; using X" | Auto-fallback |
| Network error (GitHub issue fetch) | "Couldn't load issue from GitHub" | Yes (clear issue) |
| Invalid project path | "Project path not found" | Yes (select different project) |

### Edge Cases

**Long goal text:**
- Wraps to multiple lines (up to 6 reserved)
- Monospace font respects line width; no overflow
- Excess text scrolls within field

**Many attachments:**
- Strip scrolls horizontally (or wraps to second row)
- Max thumbnail size: 48 × 48 pt
- Visible count: ~8–10 before scroll

**Very long branch name:**
- Truncated middle in Launch preview: `feature/…/cleanup`
- Full name visible in tooltip

**Rapid agent switches:**
- Model list updates asynchronously (animation smooth)
- Create button remains interactive during fetch
- Error shows if fetch fails

**Session creation timeout:**
- After 30s, show "Creation taking longer than expected…"
- Offer "Cancel" or "Keep waiting"
- Session is still being created in background

---

## Mockup ASCII

```
╔════════════════════════════════════════════════════════════════╗
║                                                                ║
║  What would you like the agent to do?                         ║
║  Implement the user auth flow with GitHub OAuth.             ║
║  Store tokens securely in the system keychain.               ║
║                                                                ║
║  ┌─────────────────────────────────────────────────────────┐  ║
║  │ 🌅 icon [Attachment: screenshot.png]      [×]          │  ║
║  └─────────────────────────────────────────────────────────┘  ║
║                                                                ║
║  [Link issue #…]                                             ║
║                                                                ║
║  ┌────────────────┐ ┌────────────────┐ ┌────────────────┐    ║
║  │ WORKSPACE      │ │ AGENT          │ │ LAUNCH         │    ║
║  │                │ │                │ │                │    ║
║  │ [Flotilla ▼]   │ │ 🔷 Claude Code │ │ 🌿 New branch │    ║
║  │                │ │ [Icons]        │ │ flotilla/auth  │    ║
║  │ ☐ New worktree │ │ Sonnet (▼)     │ │ $ claude ask … │    ║
║  │                │ │ Medium (▼)     │ │ [Act ⟨ Plan]   │    ║
║  └────────────────┘ │                │ │                │    ║
║  ⚠️ Shared checkout │                │ │ Spacer         │    ║
║                     └────────────────┘ └────────────────┘    ║
║                                                                ║
║  ⌥↩ new line · ⌘V paste image · ⌘↩ create     [Cancel]    ║
║                                              [Create →]      ║
╚════════════════════════════════════════════════════════════════╝
```

---

## State Diagram

```
                  ┌──────────────────┐
                  │  Empty / Initial │
                  └────────┬─────────┘
                           │
              ┌────────────┴────────────┐
              ▼                         ▼
        ┌───────────┐          ┌────────────┐
        │ User Edits│          │ No Changes │
        │ Goal      │          │ (Ready)    │
        └─────┬─────┘          └────────────┘
              │
        ┌─────┴──────────┐
        ▼                ▼
    ┌────────┐      ┌──────────┐
    │Invalid │      │Valid     │
    │(Empty) │      │(Has Text)│
    └────────┘      └────┬─────┘
                         │
                 ┌───────┴────────┐
                 ▼                ▼
            ┌─────────┐    ┌────────────┐
            │Creating │    │Can Cancel/ │
            │  ...    │    │ Modify     │
            └────┬────┘    └────────────┘
                 │
        ┌────────┴────────┐
        ▼                 ▼
    ┌────────┐       ┌──────────┐
    │ Error  │       │ Success  │
    │ Show   │       │ Close &  │
    │Banner  │       │ Navigate │
    └────────┘       └──────────┘
```

