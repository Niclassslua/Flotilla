# Flotilla for Linux

From the repository root, build and launch with:

```sh
cargo run --manifest-path core/Cargo.toml --locked -p flotilla-rune-mvp
```

Files, Skills, and Rules use the same Monaco Editor version and Flotilla theme as
the Mac app. The Debian package includes a pinned Electron offscreen host and
offline Monaco assets. For a source checkout, prepare those assets once and
point the app at them:

```sh
Scripts/prepare-rune-monaco.sh build/linux/monaco
FLOTILLA_MONACO_DIR="$PWD/build/linux/monaco" cargo run --manifest-path core/Cargo.toml --locked -p flotilla-rune-mvp
```

The first preparation downloads Electron 45.2.3 and Monaco Editor 0.45.0,
verifies their SHA-256 digests, and caches the archives under
`~/.cache/flotilla-rune/monaco`. Monaco itself runs offline after preparation.

Rune uses the shared Rust Core for sessions, worktrees, hook observation, metadata discovery, and tmux pane recovery. The default profile is `$XDG_DATA_HOME/flotilla-rune` (or `~/.local/share/flotilla-rune`) and the tmux socket is `flotilla-rune`. Set `FLOTILLA_RUNE_DATA_DIR` and `FLOTILLA_RUNE_TMUX_SOCKET` for an isolated profile. On reopening, Rune resumes observation of live panes and reconciles exited panes. Restart and Restart Fresh are explicit actions.

The Create Session sheet offers installed Claude Code, Codex CLI, OpenCode, and Antigravity executables. Leaving Model and Effort on Default preserves the selected provider's defaults. Ctrl+N opens New Session, Ctrl+/ focuses Navigator search, and Ctrl+W returns to Home. Alt+Left and Alt+Right move through workspace history. Ctrl+click extends Navigator selection. Shift while dragging selects terminal text even when the running app uses mouse reporting. Ctrl+Shift+C/V copy and paste. OSC 52 writes are supported. To allow escape-sequence clipboard reads in the focused terminal, launch with `FLOTILLA_RUNE_ALLOW_OSC52_READ=1`.

## Ubuntu packages

The initial baseline is Ubuntu 24.04 LTS with Git 2.43+ and tmux 3.4+. Build the `.deb` on the target architecture (arm64 or amd64) with a Vulkan-capable desktop or Mesa's software Vulkan driver.

```sh
Scripts/package-rune-deb.sh build/linux
sudo apt install ./build/linux/flotilla-rune_0.3.0_$(dpkg --print-architecture).deb
flotilla-rune
```

Install coding-agent CLIs separately. See [Linux verification](../../docs/linux-verification.md) for the architecture and provider results.

## Fixture gallery

`--fixture mixed-statuses` starts Rune with a bundled read-only fleet. Set `FLOTILLA_DEMO_DATA=mixed-statuses` on the Mac Ephemeral app to use the same fleet in memory.

Use a 1280×820 desktop window with scale 1 on Linux and grant the Mac capture runner Screen Recording and Accessibility access. Run from the repository root:

```sh
# Mac
make build-ephemeral
python3 Scripts/rune-gallery.py --mac-app 'build/DerivedData/Build/Products/Ephemeral/Flotilla Ephemeral.app' --output build/rune-gallery

# Linux
python3 Scripts/rune-gallery.py --rune-bin /path/to/debug/flotilla-rune-mvp --output build/rune-gallery

# With both platforms' output in the same directory
python3 Scripts/rune-gallery.py --compare --output build/rune-gallery
```

The gallery pairs each macOS screenshot with its headless Rune render. For native display diagnostics, run the Linux command inside the target display session with `--display x11` or `--display wayland` (Sway).

See the [desktop parity gallery](../../docs/plans/desktop-ui-parity-gallery.md) for whole-window captures and custom cases.

The comparison reports missing AXIDs/widget keys and deviations over 2 points. The debug headless harness exercises live session behavior with isolated scripted providers, independent of gallery rendering.
