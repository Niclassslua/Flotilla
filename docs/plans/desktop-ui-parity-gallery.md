# Desktop UI parity gallery

Capture both apps from the same source revision with the shared fleet fixtures.
The built-in cases use dark appearance at 1280 × 820 logical points and 1×.
Leave the Navigator visible, search empty, and Changes closed. Dismiss Mac
onboarding for the empty Home case.

```sh
# Linux, after building the Rune debug binary
python3 Scripts/rune-gallery.py --whole-window --rune-bin core/target/debug/flotilla-rune-mvp --output build/desktop-parity
# macOS, after building the Ephemeral app
python3 Scripts/rune-gallery.py --whole-window --mac-app 'build/DerivedData/Build/Products/Ephemeral/Flotilla Ephemeral.app' --output build/desktop-parity
# With the captured files together
python3 Scripts/rune-gallery.py --whole-window --compare --output build/desktop-parity
```

Mac capture needs Accessibility and Screen Recording permission. Run it
serially with other Ephemeral inspection. Rune capture uses an isolated profile
and tmux socket. To also collect a native Linux screenshot, use `--display x11`
(xdotool and ImageMagick) or `--display wayland` (Sway at 1× and grim).

Take the full app content as the common origin, including the Mac toolbar
and traffic lights. Exclude outer shadows and window-manager decorations.
For manual captures, each pair uses
`<fixture>.<surface>.<appearance>.<width>x<height>@<scale>x` as its stem, with
`.mac.png` and `.mac.json` or `.rune.png` and `.rune.json` suffixes. Mac bounds
are a map from AX identifiers to `[x, y, width, height]` in logical points.
Rune uses its original `--tree` output. Record the source revision, scale,
and selection with the captures.

The whole-window command writes `index.html`. Hover or keyboard-focus a screenshot to see mapped bounds. The table shows each platform's absolute coordinates and signed Rune-minus-Mac deltas. A delta greater than two points in any component is a visual review cue. A missing file, missing required control, invalid bounds, or incompatible raster size produces a named finding and a nonzero compare exit. Reviewers approve appearance separately.

For later surfaces, use `--whole-window --compare --cases cases.json` with a list of cases containing `fixture`, `surface`, `appearance`, `size` (logical width and height), `scale` (integer), and `project` and `session` (UUIDs or null). For a selected live session outside the shared fleet, also supply `session_title`. Choose a distinct surface name for each different selection or open panel at the same size. Supply manual captures at the resulting stems and add or override required anchors in `controls`. Each control label maps to a two-item list containing the Mac AXID and the Rune widget key. For example, a New Session case can add `"Goal field": ["CreateSession.GoalField", "goal"]`. The capture commands automate the five startup cases.

The legacy filenames and command still work. Omit `--whole-window` from the Mac and Rune capture commands and use one output directory for both. Then run `python3 Scripts/rune-gallery.py --compare --output build/desktop-parity/mvp`. This retains the original sidebar-local comparison and Rune MVP size checks.

See the [Mac reference captures](mac-reference/README.md) for surface
checklists and [Linux verification](../linux-verification.md) for recorded
platform acceptance.
The [Rune visual parity audit](../rune-visual-parity.md) records the current
comparison and the first implementation pass.
