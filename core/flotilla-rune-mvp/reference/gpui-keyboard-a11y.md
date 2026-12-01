# Keyboard & Accessibility Support for GPUI Views

Flotilla's GPUI views (`sidebar.rs`, `session_view.rs`, `create_session.rs`) now include keyboard navigation and semantic accessibility labels using GPUI's `accessible()` and `label()` helpers.

## Sidebar (`sidebar.rs`)

### Keyboard Navigation

| Key | Action |
|-----|--------|
| **↑** | Navigate up to previous session (cycle at bottom) |
| **↓** | Navigate down to next session (cycle at top) |
| **Enter** | Select current session (already selected on navigate) |
| **Escape** | Deselect session and clear focus |
| **Space** / **Right** | Expand project at current focus |
| **Left** | Collapse project at current focus |
| **Ctrl+F** | Focus search field |

### Implementation

- **`FocusedIndex`**: `SidebarState` tracks focused session by index via `focused_index` field.
- **Flattening**: `flatten_visible_sessions()` creates a linear list (projects + general) for navigation order.
- **Wrapping**: Up/Down cycle at bounds (bottom wraps to top, top wraps to bottom).
- **Search focus**: `search_focused` flag managed by `focus_search()` / `blur_search()`.

### Accessibility Labels

- **Search bar**: `role: SearchBox`, label: "Search sessions"
- **Projects**: `role: Button`, label: "Project: {name}. {count} sessions. Space or Right to expand/collapse."
- **Sessions**: `role: Button`, label: "Session: {title}. Status: {status_text}. {provider} · {time} ago. Press Enter to select."
  - Status description semantic: e.g., "Status: working, teal" or "Status: waiting for input, orange"

### Focus Indicators

- Teal border (`rgb(0x4D, 0xD0, 0xE1)`) on focused search bar.
- Teal border on focused session row.
- Skip-link patterns can be built on top for direct project/general sections access.

---

## Session View (`session_view.rs`)

### Keyboard Navigation

| Key | Action |
|-----|--------|
| **Tab** | Cycle focus: sidebar → terminal → buttons → sidebar |
| **Shift+Tab** | Reverse cycle: buttons → terminal → sidebar → buttons |
| **Escape** | Return focus to sidebar |
| **Other input** | Forward to PTY if terminal is focused |

### Implementation

- **`FocusRing` enum**: `Sidebar`, `Terminal`, `ActionButtons` track active region.
- **Methods**:
  - `cycle_focus_forward()`: Tab navigation.
  - `cycle_focus_backward()`: Shift+Tab navigation.
  - `focus_sidebar()`: Escape key returns to sidebar.
  - `forward_to_pty_if_focused(input)`: Returns true if terminal owns input.
  - `current_focus()`: Query current ring.

### Accessibility Labels

- **Status badge**: 
  - Semantic description: "Session is working. Status: working, teal." or "Session waiting for input: {reason}. Status: waiting, orange." etc.
  - Communicates state *and* color to screen readers.
- **Terminal grid**: 
  - `role: Log`, label: "Terminal output"
  - Focus ring (teal border) when focused.
- **Settings button**: `role: Button`, label: "Settings button"

---

## Create Session Modal (`create_session.rs`)

### Keyboard Navigation

| Key | Action |
|-----|--------|
| **Tab** | Cycle focus through form fields (and buttons) |
| **Shift+Tab** | Reverse cycle |
| **Enter** | Submit form (if valid) in Title, Goal, or Create button |
| **Escape** | Close modal without submit |

### Implementation

- **`FormField` enum**: Title, Goal, Project, Agent, Model, Effort, CancelButton, CreateButton.
- **Methods**:
  - `focus_next()`: Move to next field (wraps).
  - `focus_prev()`: Move to previous field (wraps).
  - `should_submit_on_enter()`: True if in Title, Goal, or Create button.
  - `is_text_input_focused()`: True if in Title or Goal (for text input).
  - `handle_tab()`, `handle_shift_tab()`, `handle_enter()`, `handle_escape()` – event handlers.

### Accessibility Labels

Each field has:
- **Text inputs (Title, Goal)**: `role: TextBox`, label: "{field name}. {required/optional}."
- **Dropdowns (Project, Agent, Model, Effort)**: `role: ComboBox`, label: "{field name}. Currently selected: {value}."
- **Buttons**: `role: Button`, label: "Cancel/Create button. {hint}."

### Focus Indicators

- Teal border (`rgb(0x4D, 0xD0, 0xE1)`) on focused fields and buttons.
- Light teal for Create button to maintain contrast over orange background.

---

## Screen Reader Testing

### macOS VoiceOver

```bash
# Enable VoiceOver
Cmd + F5

# Test navigation
# - Arrow keys move through sidebar sessions
# - Tab cycles focus zones in session view
# - Tab/Shift+Tab navigate form fields in create modal
# - Screen reader announces status, field names, validation errors
```

### Linux (Orca or similar)

Same keyboard patterns. Verify GNOME Accessibility Settings enable active screen reader.

---

## Implementation Notes

### GPUI Helpers Used

- **`accessible(|a| a.label(...).role(...))`**: Annotate interactive elements.
- **`border_if(condition, px(1.0))` and `border_color_if()`**: Render teal focus rings conditionally.
- **Semantic status text**: Badges describe colors by name (e.g., "teal", "orange") not just hex codes.

### No Automatic Focus Management

- Keyboard event handling (Tab, Escape, Arrow keys) is called from the host (Rust + GPUI runtime).
- Views expose methods (`cycle_focus_forward()`, `navigate_down()`, etc.); the event loop dispatches to them.
- Focus state persists in `SidebarState`, `FocusRing`, and `FormField` for consistent UI feedback.

### Deferred Interactions

- Dropdowns (Project, Agent, Model, Effort) in create modal are currently static text. Full ComboBox interaction (open/close, arrow selection within dropdown) can be added in future passes.
- PTY forwarding in `session_view.rs` is a stub; terminal capture and dispatch layer is in the host.

---

## Future Enhancements

1. **Skip Links**: Direct navigation to "Projects" or "General Sessions" sections.
2. **Live Region Announcements**: Use ARIA-live regions for session status changes.
3. **Dropdown Expansion**: Implement full dropdown keyboard interaction (Space to open, Arrow to navigate, Enter to select).
4. **Keyboard Shortcut Help**: Modal (?) that lists all keyboard shortcuts with descriptions.
5. **High Contrast Mode**: Adjust focus ring colors and text contrast for WCAG AAA compliance.

---

## Testing Checklist

- [ ] Sidebar: Up/Down navigate sessions; Enter selects; Escape deselects.
- [ ] Sidebar: Space/Right/Left expand/collapse projects.
- [ ] Sidebar: Ctrl+F focuses search; Escape blurs it.
- [ ] Session: Tab cycles sidebar → terminal → buttons; Shift+Tab reverses.
- [ ] Session: Escape returns focus to sidebar.
- [ ] Create Modal: Tab cycles all fields + buttons; Shift+Tab reverses.
- [ ] Create Modal: Enter in Title/Goal/Create button submits if valid.
- [ ] Create Modal: Escape closes without submit.
- [ ] All focused elements have visible teal border.
- [ ] VoiceOver reads all labels and status descriptions correctly.
- [ ] Status badges announce color semantically (e.g., "teal", not hex).
