# Desktop parity gallery capture procedure

The L1 and L2 capture reference is `fbabf39f0c7fdfd3b27634ece159f0ced3f414f7` (Complete Rune M3 parity and acceptance). Capture the shared fleet fixtures in dark appearance, at 1280 × 820 logical points and 1×, with the Navigator visible and search empty.

| Fixture | Surface | Project UUID | Session UUID |
| --- | --- | --- | --- |
| empty | overview | — | — |
| mixed-statuses | focus | `6ba7b810-9dad-11d1-80b4-00c04fd430c8` | `550e8400-e29b-41d4-a716-446655450001` |
| crash-scenario | focus | `6ba7b810-9dad-11d1-80b4-00c04fd430c8` | `550e8400-e29b-41d4-a716-446655470001` |
| long-titles | focus | `6ba7b810-9dad-11d1-80b4-00c04fd430c8` | `550e8400-e29b-41d4-a716-446655450001` |
| many-projects | focus | `00000000-0000-0000-0000-000000000064` | `550e8400-e29b-41d4-a716-446655450001` |

The apps choose the lowest session UUID on fixture launch. Leave Changes closed for Focus; dismiss onboarding if it opens on the Mac empty fixture. The Rune MVP opens its empty workspace for the overview case.

## Capture handoff

Use `build/desktop-parity-l2/whole-window/` for the shared inputs. The stem is `<fixture>.<surface>.<appearance>.<width>x<height>@<scale>x`. Save an app-content PNG and bounds JSON as `<stem>.mac.png` and `<stem>.mac.json` or `<stem>.rune.png` and `<stem>.rune.json`. For example, `mixed-statuses.focus.dark.1280x820@1x.mac.png` pairs with `mixed-statuses.focus.dark.1280x820@1x.rune.png`. Keep legacy `<fixture>.<platform>.*` files in a separate directory for the original MVP comparison.

Use the top-left of the full app content as (0, 0), with x increasing right and y increasing down. Keep the Mac toolbar band in the screenshot and coordinate system because it hosts the app's global controls. Omit outer shadow and desktop or window-manager borders. Mac native traffic lights remain visible in the capture as a chrome difference. Record the observed scale, any resampling, the source commit, and any deviations from the agreed selection or size alongside the captures.

The Mac JSON is a flat map of AX identifiers to `[x, y, width, height]` in logical points. Record the toolbar AX frame as `Gallery.NativeToolbar`, the window frame relative to the origin as `Gallery.Window`, and the native buttons as `Gallery.Native.Close`, `Gallery.Native.Minimize` and `Gallery.Native.Zoom`. The Rune JSON is the original `--tree` output. The corresponding bounds are absolute to the Rune content origin.

## Regenerate and compare

Build Rune from the reference tree for the baseline. This also keeps local shell changes and the root workspace's lockfile out of the reference build. The gallery can run on a Mac host after the two platforms have written their inputs to the same directory.

```sh
mkdir -p build/desktop-parity-l2/reference
git archive fbabf39f0c7fdfd3b27634ece159f0ced3f414f7 | tar -xf - -C build/desktop-parity-l2/reference
# In the Linux shell, from the repository root
(cd build/desktop-parity-l2/reference/core && cargo build --locked -p flotilla-rune-mvp)
python3 Scripts/rune-gallery.py --whole-window --rune-bin build/desktop-parity-l2/reference/core/target/debug/flotilla-rune-mvp --output build/desktop-parity-l2/whole-window
# On macOS, with a Flotilla Ephemeral build from the same commit
python3 Scripts/rune-gallery.py --whole-window --mac-app 'build/DerivedData/Build/Products/Ephemeral/Flotilla Ephemeral.app' --output build/desktop-parity-l2/whole-window
python3 Scripts/rune-gallery.py --whole-window --compare --output build/desktop-parity-l2/whole-window
```

Run the Mac capture serially with other Ephemeral inspection. It requires Accessibility and Screen Recording permissions, resizes the window, dismisses fixture onboarding, measures the original backing scale, and downsamples the screenshot to 1× when necessary. With a native Linux display, add `--display x11` (xdotool and ImageMagick) or `--display wayland` (Sway with a 1× output and grim). The Rune helper gives each fixture a temporary data directory and tmux socket. Native screenshots are supplemental evidence. The paired Rune image and bounds come from the same deterministic render at one second.

The whole-window command writes `index.html`. Hover or keyboard-focus a screenshot to see mapped bounds. The table shows each platform's absolute coordinates and signed Rune-minus-Mac deltas. A delta greater than two points in any component is a visual review cue. A missing file, missing required control, invalid bounds, or incompatible raster size produces a named finding and a nonzero compare exit. Reviewers approve appearance separately.

For later surfaces, use `--whole-window --compare --cases cases.json` with a list of cases containing `fixture`, `surface`, `appearance`, `size` (logical width and height), `scale` (integer), and `project` and `session` (UUIDs or null). For a selected live session outside the shared fleet, also supply `session_title`. Choose a distinct surface name for each different selection or open panel at the same size. Supply manual captures at the resulting stems and add or override required anchors in `controls`. Each control label maps to a two-item list containing the Mac AXID and the Rune widget key. For example, a New Session case can add `"Goal field": ["CreateSession.GoalField", "goal"]`. The capture commands automate the five startup cases.

The legacy filenames and command still work. Omit `--whole-window` from the Mac and Rune capture commands and use one output directory for both. Then run `python3 Scripts/rune-gallery.py --compare --output build/desktop-parity-l2/mvp`. This retains the original sidebar-local comparison and Rune MVP size checks.

## Recorded baseline

Captured December 4, 2026. Linux used OrbStack Ubuntu 24.04.5 LTS on arm64, kernel `7.2.12-orbstack-00394-gbecdd6130068`, Rust `1.100.1 (20ddd0171 2026-11-25)`, tmux 3.4 and Git 2.43.0. Native runs used the existing Xfce/TigerVNC X11 display `:1` at 1600 × 1000 and a disposable Sway 1.9 headless Wayland output at 1600 × 1000 and 1×. Mac used macOS 27.0.1 (26A434), arm64, Xcode 27.2 (27B52) and an ad-hoc-signed Ephemeral build at the same commit. Agent 1 supplied all five native Mac captures at Retina 2× downsampled to 1×, with bounds in original logical points. [L1 Mac reference](mac-reference/README.md)

- The [MVP gallery](../../build/desktop-parity-l2/mvp/index.html) combines fresh captures from the pinned Rune build with the archived Mac inputs in `build/rune-gallery`. The original comparison returned 0 for all five fixtures, with no geometry differences above two points. It also returned 0 after copying the new 1× pairs into [legacy filenames](../../build/desktop-parity-l2/mvp-fresh/index.html).
- The [whole-window gallery](../../build/desktop-parity-l2/whole-window/index.html) has five complete screenshot pairs and five captures each from native X11 and Wayland. The [named findings](../../build/desktop-parity-l2/whole-window/findings.txt) show both missing Rune shell regions in every case. The four Focus fixtures use the Mac terminal placeholder, so the live `TerminalView-<title>` AX geometry is unavailable in those fixtures.
- The `mixed-statuses` Search anchor shows the layout change visible from the common origin. macOS places `Sidebar.Search` at `[93, 68, 249, 15]` and Rune places `search` at `[31, 16, 233, 13.75]`. The signed delta is `[-62, -52, -16, -1.25]` points. See the report for each fixture.
- Rune's nine unit tests passed. The isolated lifecycle harness passed on `flotilla-m3-arm64-clean` with Ubuntu 24.04.5, arm64, tmux 3.4, Git 2.43.0 and Python 3.12.3. It exercised create, persisted selection, input and resize, status, reattach, restart, delete, Git diff, shortcuts, and failure modes. On the regular VM, `/usr/local/bin/codex` made the missing-provider scenario fail its precondition.

### Native chrome review record

| Difference | Treatment | Review |
| --- | --- | --- |
| macOS traffic lights | Keep them visible and list their bounds separately. The empty Mac case measured Close at `[18, 18, 16, 16]`, Minimize at `[41, 18, 16, 16]` and Zoom at `[64, 18, 16, 16]`. | Approved (L8): native platform difference; Linux omits traffic lights. |
| Window shadow and external manager decorations | The comparison captures the Mac window without its shadow and Rune app content without external decorations. X11 captures the client window, and the isolated Sway capture requests a borderless client. | Approved (L2/L8): shared capture boundary. |
| macOS unified toolbar | Preserve the full `[0, 0, 1280, 52]` band because it contains the wordmark, history and global actions. L3 implemented `global-bar` and `project-tool-rail` in Rune. | Approved (L8): opaque Linux toolbar (`#1C1C20`) and rail (`#121216`) match Mac `52 pt` bar / `56 pt` rail geometry. |

### Verification commands run for L2

```sh
rtk proxy mkdir -p build/desktop-parity-l2/mvp
rtk proxy zsh -c 'set -e; mkdir -p build/desktop-parity-l2/reference; git archive fbabf39f0c7fdfd3b27634ece159f0ced3f414f7 | tar -xf - -C build/desktop-parity-l2/reference; cp build/rune-gallery/*.mac.{json,png} build/desktop-parity-l2/mvp/'
rtk proxy orb -m flotilla-linux sh -lc 'set -eu; cd build/desktop-parity-l2/reference/core; export CARGO_TARGET_DIR=/home/niclasfrey/flotilla-target; cargo build --locked -p flotilla-rune-mvp; profile=$(mktemp -d /tmp/flotilla-l2.XXXXXX); export FLOTILLA_RUNE_DATA_DIR=$profile/data TMUX_TMPDIR=$profile FLOTILLA_RUNE_TMUX_SOCKET=flotilla-l2 DISPLAY=:1; trap '\''tmux -L "$FLOTILLA_RUNE_TMUX_SOCKET" kill-server 2>/dev/null || true; rm -rf "$profile"'\'' EXIT; python3 ../Scripts/rune-gallery.py --rune-bin "$CARGO_TARGET_DIR/debug/flotilla-rune-mvp" --display x11 --output ../../mvp; python3 ../Scripts/rune-gallery.py --compare --output ../../mvp'
rtk proxy orb -m flotilla-linux sh -lc 'DISPLAY=:1 python3 Scripts/rune-gallery.py --whole-window --rune-bin "$HOME/flotilla-target/debug/flotilla-rune-mvp" --display x11 --output build/desktop-parity-l2/whole-window'
rtk proxy orb -m flotilla-linux sh build/desktop-parity-l2/capture-wayland.sh
rtk proxy orb -m flotilla-linux sh -lc 'set -eu; cd build/desktop-parity-l2/reference/core; export CARGO_TARGET_DIR=/home/niclasfrey/flotilla-target; cargo test --locked -p flotilla-rune-mvp; python3 ../Scripts/test-rune-headless.py --binary "$CARGO_TARGET_DIR/debug/flotilla-rune-mvp"'
rtk proxy orb -m flotilla-linux sh -lc 'cp "$HOME/flotilla-target/debug/flotilla-rune-mvp" build/desktop-parity-l2/flotilla-rune-mvp'
rtk proxy orb -m flotilla-m3-arm64-clean sh -lc 'set -eu; cat /etc/os-release; tmux -V; git --version; python3 --version; cd build/desktop-parity-l2/reference/core; python3 ../Scripts/test-rune-headless.py --binary ../../flotilla-rune-mvp'
rtk proxy python3 Scripts/rune-gallery.py --compare --output build/desktop-parity-l2/mvp
rtk proxy python3 Scripts/rune-gallery.py --whole-window --compare --output build/desktop-parity-l2/whole-window
rtk proxy python3 build/desktop-parity-l2/check-gallery.py
rtk proxy swiftc -module-cache-path /tmp/flotilla-gallery-swift-cache -typecheck Scripts/rune-gallery-mac.swift
rtk proxy python3 Scripts/rune-gallery.py --mac-app 'build/DerivedData/Build/Products/Ephemeral/Flotilla Ephemeral.app' --whole-window --output build/desktop-parity-l2/mac-check
rtk proxy git diff --check
```

The local [Wayland capture script](../../build/desktop-parity-l2/capture-wayland.sh) starts and stops its own Sway compositor, then points the gallery at it. Its five PNGs were copied alongside the X11 and paired captures. The [gallery checks](../../build/desktop-parity-l2/check-gallery.py) exercise the real pairs, named missing controls and files, alternate surface/appearance/size, signed deltas, and raster size validation.

The L2 Mac helper smoke check captured empty, then stopped to give Agent 1 exclusive use of Ephemeral. Agent 1 built the reference with `rtk proxy make build-ephemeral EPHEMERAL_SIGNING_OVERRIDE=` and compiled the PID-scoped inspection helper with `rtk proxy swiftc -module-cache-path /tmp/flotilla-l1-swift-cache docs/plans/mac-reference/inspect-window.swift -o /tmp/flotilla-l1-inspect`. The L1 run AX-resized each window and captured it using `screencapture -x -o -l`; `sips -z 820 1280` produced the 1× inputs. Agent 1 verified the toolbar and traffic-light bounds for all five windows in a second AX pass at the same logical size. [L1 Mac reference](mac-reference/README.md) · [L1 reproduction commands](mac-reference/reproduce.md)
