# Rune shell and Navigator verification

The [surface handoff](desktop-ui-parity-l3-handoff.md) owns the L4–L7 integration contract. L3 uses the L2 whole-window capture keys and a separate output directory. The shared gallery scripts and fixtures stayed with L2.

## Routes and availability

| Command | L3 behavior |
| --- | --- |
| Wordmark and rail Home | Open Home through workspace history. The full Home dashboard and project setup controls have their own assignment. |
| Navigator project and session rows | Open the project overview or that exact session’s Focus. Ctrl+click marks a collection and keeps the existing detail. Project disclosure and search change the list without changing the displayed destination or its history. |
| Project Git, Issues, Files, Skills and Rules | Enabled for a single project, including a collection entirely within that project. Each opens a scoped destination with the project name and a deferred-content message. Git opens Commits. The rail disables project tools for no project, general sessions, or a collection spanning projects. |
| Grid and Board | Show disabled toolbar controls. The fleet presentation and recency commands arrive with their companion work. |
| All Sessions, session groups and smart lists | No shell destination or key binding in L3. These arrive with fleet scope and the session group bar. |
| Keep Awake and Settings | Show disabled toolbar controls. |
| Command Palette | Shows a disabled toolbar control until L6. Reserve Ctrl+Shift+K on Linux so Ctrl+K reaches the terminal. L6 owns the binding and keyboard result handling. |
| Review and handoff | No shell control or key binding in L3. Their actions depend on their respective workflows. |
| New Session, Focus lifecycle commands and session Changes | Continue through the existing launcher, session commands and Changes toggle. L4, L5 and L7 own feature parity inside those surfaces. |

## Linux keys

| Input | L3 behavior and check |
| --- | --- |
| Alt+Left / Alt+Right | Back and Forward. Arrow keys avoid reliance on which layer of the keyboard produces brackets. Checked scripted routes and native X11 navigation from a focused terminal. |
| Ctrl+N | Opens the existing launcher from terminal input or search. Checked both on X11. The pinned control used the same action to create a disposable live session. |
| Ctrl+/ and Ctrl+F | Focus Navigator search, revealing the Navigator if hidden. Checked Ctrl+/ on X11 and in fixture scripts. Ctrl+F remains an alias. |
| Ctrl+W | Returns to Home through history. Covered by the existing focused-terminal lifecycle scenario. |
| Ctrl+Shift+C / Ctrl+Shift+V | Retain the terminal clipboard bindings. |
| Ctrl+C, Ctrl+K and Escape | A disposable raw-mode agent recorded exactly `03 0b 1b` from native X11 key presses. Escape consumed by the launcher sent zero bytes to the PTY and restored focus. Typing immediately after Escape and outside-click dismissal reached the original pane. Escape in search clears the filter. |

## Gallery

The [whole-window gallery](../../build/desktop-parity-l3/gallery/index.html) pairs all five L1 fixtures at 1280 × 820 and mixed-statuses at 1280 × 692. The [visual review sheet](../../build/desktop-parity-l3/gallery/visual-review.jpg) shows all six pairs. The L1 reference images are native Mac 2× captures downsampled to 1×. Rune paired captures use the Linux deterministic 1× render with the same window dimensions. The standard-size cases include native X11 and Sway Wayland screenshots. [L1 capture details](mac-reference/README.md)

- The full global bar, 56-point rail and detail origin match the Mac shell layout. In mixed-statuses, standard and compact search geometry differs by at most 1.25 points. The pinned button moves from y=766 to y=638 and the list viewport loses 128 points, matching L1. An X11 resize request for 1100 × 600 clamped to Rune’s 1200 × 692 content minimum.
- The gallery flags the native toolbar button bounds. Rune uses 36-point controls inside its 52-point opaque toolbar band. The Mac AX button bounds span the toolbar height. Linux keeps its window-manager title bar outside the app-content capture and uses opaque surfaces, bundled Inter, and portable icons.
- The dense fleet shows a 45-point Search width difference. macOS reserves room for its bulk Expand All / Collapse All menu. Rune supports per-project disclosure and keeps that space available for search. Rune keeps its existing recency ordering for live sessions and uses UUID order for the recorded fixture fleets.
- The current Home and Focus interiors remain visibly different. Named Mac fixtures show a terminal placeholder, so the comparison exited 1 for the missing Mac live-terminal anchor in the five Focus pairs. The shell regions and required Rune anchors are present. The live terminal was exercised separately. Visual sign-off, real-provider behavior and native Wayland input are part of installed acceptance. [Comparison findings](../../build/desktop-parity-l3/gallery/findings.txt)

## Reproduction

Run the Cargo commands inside Linux, from the repository root. On this host the Linux commands ran through `rtk proxy orb -m flotilla-linux sh -lc`. The [scenario driver](../../build/desktop-parity-l3/verify-shell.py) uses isolated profiles and reuses the test harness helpers. The [gallery inputs](../../build/desktop-parity-l3/cases.json) extend L2’s cases with compact geometry and rail controls.

```sh
rtk proxy cargo build --manifest-path core/Cargo.toml --locked --offline -p flotilla-rune-mvp
rtk proxy cargo test --manifest-path core/Cargo.toml --locked --offline -p flotilla-rune-mvp
rtk proxy python3 build/desktop-parity-l3/prepare-gallery.py
rtk proxy python3 Scripts/rune-gallery.py --whole-window --rune-bin "$rune_bin" --display x11 --output build/desktop-parity-l3/gallery
rtk proxy "$rune_bin" --fixture mixed-statuses --size 1280x692 --scale 1 --at 1 --realtime --settle --snap build/desktop-parity-l3/gallery/mixed-statuses.compact.dark.1280x692@1x.rune.png --tree build/desktop-parity-l3/gallery/mixed-statuses.compact.dark.1280x692@1x.rune.json
rtk proxy python3 Scripts/rune-gallery.py --whole-window --compare --cases build/desktop-parity-l3/cases.json --output build/desktop-parity-l3/gallery
rtk proxy python3 build/desktop-parity-l3/verify-shell.py "$rune_bin" fixtures
rtk proxy python3 build/desktop-parity-l3/verify-shell.py "$rune_bin" live
rtk proxy python3 Scripts/test-rune-headless.py --binary "$rune_bin"
```

Set `rune_bin` to the absolute path of the Linux build and `DISPLAY` to the X11 display for native capture and interaction. L3 used OrbStack Ubuntu 24.04 on arm64, tmux 3.4 and X11 display `:1`.

The fixture scenarios passed project → session → Back → Forward, search → clear with search focus retained, project collapse with Forward intact, branching history through Home, Navigator hide/reveal, scoped Git routing, and same-project and ambiguous collections. The [scenario recordings](../../build/desktop-parity-l3/scenarios/) include each input script, terminal-independent widget tree and capture.

All 10 Rune tests passed, including the terminal corpus. The lifecycle harness passed in `flotilla-m3-arm64-clean` after a first run timed out during creation. It exercised persisted sessions, terminal input and resize, reattach, restart, delete, Git diff and failure recovery with a disposable provider executable. The last focus-origin adjustment was checked by the Rune tests and the native X11 and fixture drivers.

The supplemental [Wayland capture script](../../build/desktop-parity-l3/capture-wayland.sh) ran on `flotilla-linux` using an isolated Sway 1.9 compositor at 1×. It reuses L2's capture procedure and stops its compositor after capturing the five standard-size fixtures.
