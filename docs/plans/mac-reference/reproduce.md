# Reproduce the Mac captures

Use a normal macOS desktop Space and grant the invoking terminal Accessibility and Screen Recording access. All commands below run from the repository root. The helper validates the Ephemeral bundle ID before attaching to a PID. Use the PID printed for each fresh launch. Switch to a clean support directory for every case and leave the installed app running.

## Build and capture the five fleet cases

```sh
rtk git rev-parse HEAD
rtk git status --short
rtk proxy sw_vers
rtk proxy xcodebuild -version
rtk proxy make build-ephemeral EPHEMERAL_SIGNING_OVERRIDE=
rtk proxy swiftc -module-cache-path /tmp/flotilla-l1-swift-cache \
  docs/plans/mac-reference/inspect-window.swift -o /tmp/flotilla-l1-inspect

app='build/DerivedData/Build/Products/Ephemeral/Flotilla Ephemeral.app'
inspect=/tmp/flotilla-l1-inspect
out=/tmp/flotilla-l1-gallery
rtk proxy mkdir -p "$out"

for fixture in empty mixed-statuses crash-scenario long-titles many-projects; do
  support=$(rtk proxy mktemp -d /tmp/flotilla-l1-fixture.XXXXXX)
  FLOTILLA_L1_PID=$(rtk proxy "$inspect" launch "$app" "$support" "$fixture")
  export FLOTILLA_L1_PID
  rtk proxy sleep 2
  surface=focus
  if [ "$fixture" = empty ]; then
    surface=overview
    rtk proxy "$inspect" press Onboarding.SkipButton
  fi
  rtk proxy "$inspect" resize 1280 820
  rtk proxy sleep 1
  stem="$out/$fixture.$surface.dark.1280x820@2x.mac"
  rtk proxy "$inspect" capture "$stem"
  rtk proxy sips -z 820 1280 "$stem.png" \
    --out "$out/$fixture.$surface.dark.1280x820@1x.mac.png"
  rtk proxy "$inspect" close
done
```

The recorded build was Xcode 27.2 (27B52). The first sandboxed build failed because SwiftPM could not write its module and manifest caches. The build above succeeded with process escalation and ad-hoc signing. The initial `rtk proxy python3 Scripts/rune-gallery.py --mac-app "$app" --output /tmp/flotilla-l1-gallery` captured empty and failed at mixed-statuses during concurrent Ephemeral launches. Agent 2 paused Mac launches for the PID-scoped rerun. The gallery capture command for future paired runs is `rtk proxy python3 Scripts/rune-gallery.py --mac-app "$app" --whole-window --output build/desktop-parity-l2/whole-window`.

The helper runs `/usr/sbin/screencapture -x -o -l WINDOW_ID STEM.png`. Save `STEM.json` as `*.mac.ax.json` beside normalized images to preserve the same logical coordinates, including duplicate AX entries. The L2 flat map retains the first bound for each identifier, with `AXToolbar → Gallery.NativeToolbar` and native Window button subroles `AXCloseButton`, `AXMinimizeButton`, and `AXFullScreenButton` mapped to `Gallery.Native.Close`, `Gallery.Native.Minimize`, and `Gallery.Native.Zoom`. A second `list` pass at the same size confirmed the three subroles and matched them to the original bounds. PNG pixel dimensions were checked from IHDR. The unresampled mixed-statuses example is retained at 2× and Home account names are redacted in the published copies.

## Shell, palette, and launcher interactions

Run each sequence on a new named mixed-statuses instance at 1280 × 820. Capture after each transition. Use `list` to check `focus`, view IDs, enabled flags and actual window size. The commands shown are the successful AX route used for the evidence.

```sh
rtk proxy "$inspect" press NewSessionButton
rtk proxy "$inspect" capture "$out/mixed-statuses.launcher.dark.1280x820@2x.mac"

# Dismiss the launcher, or launch a fresh mixed-statuses instance before this sequence.
rtk proxy "$inspect" press Toolbar.CommandPalette
rtk proxy "$inspect" capture "$out/mixed-statuses.palette.dark.1280x820@2x.mac"
rtk proxy "$inspect" value CommandPalette.Search 'Notification system'
rtk proxy "$inspect" capture "$out/mixed-statuses.palette-filtered.dark.1280x820@2x.mac"
rtk proxy "$inspect" press 'CommandPalette.Row-Working: Notification system'
rtk proxy "$inspect" capture "$out/mixed-statuses.palette-selected.dark.1280x820@2x.mac"
rtk proxy "$inspect" press Toolbar.Back
rtk proxy "$inspect" capture "$out/mixed-statuses.history-back.dark.1280x820@2x.mac"
rtk proxy "$inspect" press Toolbar.Forward
rtk proxy "$inspect" capture "$out/mixed-statuses.history-forward.dark.1280x820@2x.mac"
rtk proxy "$inspect" focus Sidebar.Search
rtk proxy "$inspect" value Sidebar.Search Notification
rtk proxy "$inspect" capture "$out/mixed-statuses.navigator-search.dark.1280x820@2x.mac"
rtk proxy "$inspect" press Toolbar.CommandPalette
rtk proxy "$inspect" value CommandPalette.Search 'New session'
rtk proxy "$inspect" press 'CommandPalette.Row-New session'
rtk proxy "$inspect" capture "$out/mixed-statuses.palette-to-launcher.dark.1280x820@2x.mac"

# From fixture Focus with overlays closed.
rtk proxy "$inspect" resize 1100 600
rtk proxy "$inspect" capture "$out/mixed-statuses.compact.mac"
rtk proxy "$inspect" resize 1800 900
rtk proxy "$inspect" capture "$out/mixed-statuses.wide.dark.1800x900@2x.mac"
```

Allow about one second after opening a surface, changing size, filtering, or pressing a row before capture. The injected `key 45 cmd`, `key 40 cmd`, `key 53`, `key 36`, `key 33 cmd`, and `key 30 cmd` attempts did not produce observable state changes on this host. Keyboard dispatch, Escape, click-outside behavior and clipboard remain source/test evidence. A Mac user can run those keyboard workflows directly in Ephemeral using the command checklist. For SwiftTerm, check `MacTerminalView.swift` in the Xcode dependency checkout around `validateUserInterfaceItem`, `paste` and `copy`.

## Disposable Git and terminal profile

The reference used a scripted Claude executable for a real local PTY without provider account calls. The shell still discovers other installed executables for the launcher visuals. Select Claude explicitly. Use a fresh path if `/tmp/flotilla-l1-live` already exists.

```sh
root=/tmp/flotilla-l1-live
rtk proxy mkdir -p "$root/bin" "$root/support" "$root/parity-a"
rtk proxy tee "$root/bin/claude" >/dev/null <<'AGENT'
#!/bin/sh
case "${1-}" in --version|-v|-V) echo '1.0.0-parity'; exit 0 ;; esac
printf '%s\n' 'Flotilla parity test terminal ready'
exec /bin/cat
AGENT
rtk proxy chmod +x "$root/bin/claude"
rtk proxy git -C "$root/parity-a" init -b main
printf 'baseline\n' > "$root/parity-a/staged.txt"
printf 'baseline\n' > "$root/parity-a/unstaged.txt"
rtk proxy git -C "$root/parity-a" add .
rtk proxy git -C "$root/parity-a" -c user.name=Parity -c user.email=parity@example.invalid commit -m Baseline
for name in staged.txt unstaged.txt untracked.txt; do
  printf 'parity fixture %s\n' "$name" > "$root/parity-a/$name"
done
rtk proxy git -C "$root/parity-a" add staged.txt

export FLOTILLA_L1_PROVIDER_PATH="$root/bin:/opt/homebrew/bin:/usr/bin:/bin"
FLOTILLA_L1_PID=$(rtk proxy "$inspect" launch "$app" "$root/support" -)
export FLOTILLA_L1_PID
rtk proxy sleep 2
rtk proxy "$inspect" press Onboarding.SkipButton
rtk proxy "$inspect" resize 1280 600
rtk proxy sleep 1
rtk proxy "$inspect" capture "$out/parity-a.home-compact.mac"
rtk proxy "$inspect" close
rtk proxy sleep 2
rtk proxy sqlite3 "$root/support/flotilla.sqlite" \
  "INSERT INTO project (id, name, rootPath) VALUES ('11111111-0000-4000-8000-000000000001', 'Parity Git', '/private/tmp/flotilla-l1-live/parity-a');"

FLOTILLA_L1_PID=$(rtk proxy "$inspect" launch "$app" "$root/support" -)
export FLOTILLA_L1_PID
rtk proxy sleep 2
rtk proxy "$inspect" resize 1726 820
rtk proxy "$inspect" press NewSessionButton
rtk proxy sleep 1
rtk proxy "$inspect" press CreateSession.ProjectPicker
rtk proxy sleep 1
rtk proxy "$inspect" press 'CreateSession.Project.Parity Git'
rtk proxy "$inspect" press CreateSession.Checkout.Main
rtk proxy "$inspect" press CreateSession.Agent.claudeCode
rtk proxy "$inspect" value CreateSession.GoalField 'Parity Git A'
rtk proxy sleep 1
rtk proxy "$inspect" capture "$out/parity-a.launcher.mac"
rtk proxy "$inspect" press CreateSession.CreateButton
rtk proxy sleep 4
rtk proxy "$inspect" capture "$out/parity-a.terminal.mac"
rtk proxy "$inspect" press SessionBar.GitSidebarToggle
rtk proxy sleep 2
rtk proxy "$inspect" capture "$out/parity-a.changes.mac"
rtk proxy git -C "$root/parity-a" status --short
rtk proxy "$inspect" press GitSidebar.Changes.File-unstaged.txt
rtk proxy sleep 2
rtk proxy git -C "$root/parity-a" status --short
rtk proxy "$inspect" capture "$out/parity-a.changes-staged.mac"
rtk proxy "$inspect" press GitSidebar.Changes.File-unstaged.txt
rtk proxy sleep 2
rtk proxy git -C "$root/parity-a" status --short
(
  set -e
  lock="$root/parity-a/.git/index.lock"
  (set -o noclobber; : > "$lock")
  trap 'rtk proxy rm -- "$lock"' EXIT
  rtk proxy "$inspect" press GitSidebar.Changes.File-unstaged.txt
  rtk proxy sleep 2
  rtk proxy "$inspect" capture "$out/parity-a.changes-error.mac"
)
rtk proxy "$inspect" press GitSidebar.Close
rtk proxy sleep 1
rtk proxy "$inspect" capture "$out/parity-a.terminal-return.mac"
```

For the worktree and Launch & Stay evidence, open New Session again and pick **Parity Git → Worktree → Claude Code**. Press `CreateSession.BackgroundButton` with an empty Goal, wait four seconds, and capture `parity-a.launch-stay.mac`. Confirm the working directory in the isolated database. Then type `Parity Git B` in Goal and launch using `CreateSession.CreateButton`. Seed only its created worktree after app launch. An earlier disposable `git worktree add -b parity-b /tmp/flotilla-l1-live/parity-b` was used to check Git setup. The capture uses the worktree created by the launcher.

```sh
db="$root/support/flotilla.sqlite"
rtk proxy sqlite3 "$db" 'SELECT title, goal, workingDirectory, worktreeBranchName FROM session;'
rtk proxy "$inspect" value CreateSession.GoalField 'Parity Git B'
rtk proxy "$inspect" press CreateSession.CreateButton
rtk proxy sleep 4
worktree=$(rtk proxy sqlite3 "$db" "SELECT workingDirectory FROM session WHERE goal = 'Parity Git B';")
case "$worktree" in "$root"/support/Worktrees/*) ;; *) exit 1 ;; esac
test -d "$worktree" || exit 1
printf 'only in this worktree\n' > "$worktree/only-in-b.txt"
rtk proxy git -C "$worktree" status --short
rtk proxy "$inspect" press SessionBar.GitSidebarToggle
rtk proxy sleep 2
rtk proxy "$inspect" capture "$out/parity-b.changes.mac"
rtk proxy "$inspect" press Toolbar.Back
rtk proxy sleep 2
rtk proxy "$inspect" capture "$out/parity-a.history-return.mac"
rtk proxy "$inspect" press Toolbar.Forward
rtk proxy sleep 2
rtk proxy "$inspect" capture "$out/parity-b.history-return.mac"
```

The app creates a distinct `flotilla-ephemeral-*` tmux server for the live run. Close the Ephemeral instance you launched using the helper and handle any quit confirmation there. The captured files and Git status are the regression evidence for this slice. No installed-app changes or application tests were needed for the documentation deliverable.
