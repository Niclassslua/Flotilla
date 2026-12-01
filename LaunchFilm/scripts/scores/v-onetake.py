"""One Take: ambient, airy, D major. The whole pull-back rides one continuously rising Shepard
tone, so the zoom out never stops climbing; the harmony changes at each level of the world."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())


def shepard(start, end, period=6.0, base=hz(38), gain=0.05):
    d = end - start
    t = t_(d)
    out = np.zeros_like(t)
    phase = (t / period) % 1
    for k in range(8):
        octave = k + phase
        f = base * 2 ** octave
        amp = np.exp(-((octave - 4) ** 2) / (2 * 1.4 ** 2))
        out += amp * np.sin(2 * np.pi * np.cumsum(f) / SR)
    fade = np.minimum(1, np.minimum(t / 1.5, (d - t) / 1.0))
    add("music", start, out * fade, gain=gain)


LEVELS = [  # (cue, chord)
    ("open", [62, 69, 73, 78]),        # Dmaj7-ish
    ("toTile", [59, 66, 69, 74]),      # Bm7
    ("toWindow", [55, 62, 66, 71]),    # Gmaj7
    ("toPhone", [57, 61, 64, 69, 71]),  # A6/9
    ("toWall", [52, 59, 64, 67, 71]),  # Em9
    ("toSail", [57, 64, 67, 71, 73]),  # A9sus
    ("sailRevealed", [50, 57, 62, 66, 69, 76]),  # Dmaj9
]
for i, (name, chord) in enumerate(LEVELS):
    start = c(name)
    end = c(LEVELS[i + 1][0]) if i + 1 < len(LEVELS) else DUR
    pad(start - 0.2, chord, end - start + 1.2, gain=0.04, bright=1400 + 300 * i, attack=0.9)
    add("music", start, bell(hz(chord[-1] + 12), 2.5, index=1.4, ratio=2.0, tau=1.0), pan=0.2, gain=0.06)

# The dot: a slow heartbeat and a ping.
for k in range(int((c("toTile") + 1.5) / BEAT)):
    st = k * BEAT
    add("drums", st, sine(55, 0.3) * expdecay(0.3, 0.09), gain=0.35 if k % 2 == 0 else 0.2)
ping(c("open") + 20 / FPS, root=74)
add("sfx", c("permission"), bell(hz(83), 0.8), pan=0.2, gain=0.1)
add("sfx", c("permission") + BEAT / 2, bell(hz(79), 0.8), pan=0.2, gain=0.09)
# The phone: a notification, the card, a tap, and the Mac's tile answering.
add("sfx", c("alert"), bell(hz(90), 0.6, index=1, ratio=2, tau=0.15), pan=0.5, gain=0.12)
add("sfx", c("alert") + 0.1, bell(hz(97), 0.6, index=1, ratio=2, tau=0.15), pan=0.5, gain=0.1)
whoosh(c("openCard"), 0.3, 0.5, pan=0.5)
click(c("tap"), 1.0, pitch=1500)
thock(c("tap"), 0.6)
for j, m in enumerate([78, 85, 90]):
    add("sfx", c("approved") + j * BEAT / 4, bell(hz(m), 1.2), pan=0.1, gain=0.1)

# The pull-back: one endless rise, a whoosh at each step outward.
shepard(c("toTile"), c("sailRevealed") + 1.0)
for name in ["toTile", "toWindow", "toPhone", "toWall", "toSail"]:
    whoosh(c(name), 1.6, 0.7, up=False)
# From the wall on, a soft pulse joins.
for n in range(cue_bar("toWall"), cue_bar("sailRevealed")):
    for beat in (0, 2):
        kick(bar(n, beat), 0.55)
    for e in range(8):
        hat(bar(n, e / 2), 0.25 if e % 2 else 0.12)
riser(c("toSail") + 1, c("sailRevealed"), 1.0)
boom(c("sailRevealed"), 1.2)
ping(c("sailRevealed"), root=74)
for j, m in enumerate([74, 78, 81, 85, 86]):
    add("music", c("sailRevealed") + 0.5 + j * BEAT / 2, bell(hz(m), 2.0, index=1.5, ratio=2.0, tau=0.8), pan=-0.3 + 0.15 * j, gain=0.07)
whoosh(c("toLockup"), 1.2, 0.7, up=False)
ping(c("lockup"), 0.7, root=74)
ping(c("finalPing"), 0.8, root=74)
