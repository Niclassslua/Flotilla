# Flotilla — launch film

A 96-second launch film for Flotilla, generated entirely from code. The picture is SwiftUI: every
frame is a pure function of time, rendered with `ImageRenderer`, motion-blurred by sub-frame
accumulation and encoded with AVFoundation. It uses the app's own `DesignSystem` (colors, glass
tint tokens, provider logos) and the real SF Pro Rounded wordmark and `sailboat.fill` mark, and the
phone shows the actual iPhone companion captured from its demo mode. The score and sound design are
synthesized in Python from the same timeline the picture uses.

## The idea

The orange period of the wordmark is handed from shot to shot and never leaves the story.

| Time | Act | What happens |
| --- | --- | --- |
| 0:00 | **Scatter** | A full orange field irises down to a blinking cursor, and one terminal unfolds from it: *One agent is easy.* Then terminals rain in on an accelerating beat and *Six is chaos.* slams in, too big for the frame. Everything dims but one buried window, whose orange *waiting for input* dot pulses: *Which one needs you?* The pile implodes into the dot, and the sound cuts out. |
| 0:07 | **Mark** | The dot pings and its shockwave blooms the desktop's light into the frame. "flotilla" slides out from behind the dot, and the sail wipes in and rises beside it. The lockup then drops into its exact slot in the app's global bar as the Liquid Glass window arrives around it. |
| 0:12 | **Launch** | ⌘N: the New Session launcher (the real Tiles design) lifts off the app toward the lens while the window racks out of focus. The goal types itself, each letter landing orange and settling to white, and the worktree preview fills in. ↩, then an orange shutter closes on the frame. |
| 0:17 | **Fleet** | The shutter opens on a tabletop view of the Grid. Six sessions drop onto it, and each agent starts working at its own moment, its output arriving in whole lines and bursts (a tool call, a pause, its result) rather than in unison. The camera straightens: *Six agents. One window.* Then it pushes into the Auth migration tile until it sits exactly where the first feature panel draws it. |
| 0:22 | **Features** | One feature every three bars. On the left, the headline and a sentence that says what is actually going on; on the right, the product rides a track. Each panel slides off as the next arrives, and five ticks show progress. *See who needs you* (a permission prompt, answered with one key). *Every agent, its own branch* (worktree lanes that fork and merge without crossing). *Hand off mid-conversation* (the agent chip's "Hand off to" menu; the conversation flies across, and a chip says what happened: the transcript is rewritten for the other agent, no model, 0 tokens). *The whole fleet, at a glance* (Board cards gliding between status columns). *Review it. Then ship it* (the diff, then *Merged into main*). |
| 0:58 | **Tour** | The review panel dissolves into the whole window, on Home as the app really draws it: the greeting and project cards, then a scroll down to *Your activity* as the default widgets land. ⌘K: the command palette filters to "graph", ↩, and the project's real Git ▸ Commits graph wipes in (lanes, merges, refs, the agent behind each commit, the selected commit's detail). ⌘, opens Settings ▸ iPhone Companion; the pointer clicks **Pair iPhone…**, the pairing sheet drops and its QR code draws itself in, then it turns into the *iPhone paired* receipt. The camera follows the receipt's iPhone glyph in. |
| 1:12 | **Companion** | The real iPhone comes out of that glyph and takes its place beside a session on the Mac. Three times something needs you, and each time the answer is a tap on the phone: *Allow* a command, *answer* a question, *approve* a plan. The orange dot carries each answer across, the Mac resumes the moment it lands, and the phone settles into the app's own answered state. It closes on *End-to-end encrypted.* |
| 1:29 | **Formation** | The phone and the Mac dissolve into a pull-back: our window is one of a whole wall of Flotillas, tilted like a tabletop, and a wave runs through it. The wall folds down to its one orange dot. The dot hops in as the period of *Your agents, in formation*, then carries on into the lockup: sail, "flotilla.", URL, and one last ping. |

Cuts between acts are either motivated (the match cut into the tile, the push through the receipt's
iPhone) or a short dissolve set in `Act.dissolve`, with the previous act still playing underneath, so
no transition passes through an empty frame.

## How it's made

- **Desktop UI** is recreated in SwiftUI from the current view code (`SessionBar`,
  `SessionTileChrome`, `FleetSidebar`, `TilesDesign`, `KanbanCard`…) at the app's real point
  sizes, then scaled up for 1080p. Liquid Glass (on by default in the app) can't be captured by
  `ImageRenderer`, since `.glassEffect` renders nothing there. So the window emulates it: the
  desktop (a plain graphite gradient) under every surface, tinted with the app's real
  `FlotillaGlassTint` opacities, with a specular rim.
- **Mac screens that are pictures of the real app.** `Sources/FilmKit/Resources/app/` holds Home,
  the commit graph, the Settings sidebar and iPhone Companion pane, and the pairing sheet and its
  receipt, rendered from the app's own views by `scripts/FilmReferenceRenderTests.swift`. Home and
  the graph are the real `HomeDashboardView` and `ProjectGraphView` on fake git histories; Settings
  and the sheet use their exact rows with stand-in addresses, so no real IPs appear. To refresh them,
  copy that file into `FlotillaUnitTests/`, run `xcodegen generate`, then
  `TEST_RUNNER_UI_TESTING=1 TEST_RUNNER_FILM_RENDER_DIR=<dir> xcodebuild -project Flotilla.xcodeproj -scheme Flotilla -destination 'platform=macOS' test -only-testing:FlotillaUnitTests/FilmReferenceRenderTests`,
  flatten `graph.png` onto `#121212` (it is rendered from the layer tree, which keeps translucent
  pills right but leaves the background transparent), crop as in `Resources/app/`, and remove the
  file again. The greeting uses the name of whoever renders it; the QR code is drawn by the film.
- **Companion screens** in `Sources/FilmKit/Resources/companion/` are real iOS Simulator captures
  of `FlotillaCompanion` in demo mode (Debug build, iPhone 17 Pro, iOS 27, dark, status bar set to
  9:41 with `xcrun simctl status_bar`): `-demo -openFirstMac`, `-scenario permission`, `question` and
  `planClaude`. The answered states (`working`, `question-answered`, `plan-approved`) are the same
  scenarios answered the way a tap on the phone does it, a moment after the answer while the session
  is back to *Working*. For the capture only, the build skipped the notification prompt, answered
  the pending card after a delay (`-filmAutoAnswer`), and named the model "Claude Sonnet 5.5" in
  `AgentCatalog` (its fallback list still says 3.7). Those edits weren't kept.
- **Motion blur** works the way a film camera's does. For each frame the renderer probes a tiny render a
  quarter-frame either side and counts changed pixels, then averages 1–16 full renders across a 180°
  shutter in float, dithers, and quantizes once.

## Sound

`scripts/soundtrack.py` reads `out/cues.json` (exported from `Timeline.swift`) and builds everything
from oscillators and noise: PolyBLEP saws, FM bells, filtered-noise whooshes and clicks (one per
typed letter), a convolution reverb, ping-pong delay and kick sidechain. It is at 100 BPM
(i – VI – III – VII), with drops on the mark (0:07), the fleet (0:17) and the fold (1:31), and it
resolves on Dm(add9) at the lockup. The signature sound is a tuned sonar ping on every appearance
of the orange dot. Mastered to −14 LUFS.

## Run it

```bash
open Package.swift             # FilmView.swift has a #Preview with a time scrubber
scripts/render.sh              # final 2160p60 (4K), motion-blurred → out/flotilla-launch.mp4
scripts/render.sh --preview    # half resolution, no blur
swift run film sheet out/sheet.png 0 2880 30   # contact sheet for review
swift run film still out/stills 600 900        # single motion-blurred frames
```

### The 9:16 cut for phones

`Variants/VerticalFilm.swift` is a 32-second 1080 × 1920 cut for Reels, Shorts and TikTok, at 120 BPM:
the chaos hook, the mark, six agents in a 2 × 3 grid, *See who needs you*, *Hand off mid-conversation*,
an approval tapped on the iPhone that lands on the Mac, and the formation lockup. Type sits high and
the product in the middle, clear of the top and bottom edges where the apps draw their own UI. Its
score is `scripts/scores/v-vertical.py`.

```bash
scripts/render-variant.sh vertical 1     # → out/variant-vertical-1080x1920.mp4
swift run film sheet out/vsheet.png 0 1920 30 --variant vertical
```

Needs Xcode (Swift 6.2+, macOS 26), `ffmpeg`, and Python 3. The render script creates `.venv` with
`numpy scipy soundfile pyloudnorm` on first run.

## Layout

```
Sources/FilmKit/
  Timeline.swift     single source of truth: acts and beat-locked cues (60 fps, 100 BPM)
  FilmView.swift     the film as a function of time; scrub preview
  Ease.swift         easing, ramps, pops, deterministic noise
  Brand/Wordmark     "flotilla." from SF Pro Rounded outlines, the sail mark, the lockup
  App/               the recreated app: backdrop and glass, window shell, tiles, terminal text, camera
  Acts/              Scatter, Mark, Launch, Fleet, Features (+ panels), Companion, End
  Resources/         companion screenshots
Sources/film/        CLI: cues | still | sheet | render
scripts/
  soundtrack.py      score and sound design synthesizer
  render.sh          cues → soundtrack → motion-blurred ProRes → H.264/AAC master + poster
```
