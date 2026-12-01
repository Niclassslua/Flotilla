"""Phase → Formation: agent loops drift out of phase in the scatter and lock into one grid."""
# ---------------------------------------------------------------------------------------------
# "Phase → Formation". The scatter is a cloud of agent loops, each running at its own tempo and
# drifting out of phase with the others. At the first drop they snap onto one grid. From then on
# every agent has a voice — Claude a warm bell, Codex a glass chime, OpenCode a dry mono synth —
# entering as their tiles land. In the handoff Claude plays the motif and Codex answers it line
# by line. At the lockup every voice plays it together, in formation.
#
# E minor, 120 BPM: Em – Cmaj7 – Am7 – Bsus4, with B leading into Em(add9) at the lockup.
CHORDS = {
    "Em": ([52, 59, 64, 67], 40),
    "Cmaj7": ([48, 55, 59, 64], 36),
    "Am7": ([45, 52, 55, 60], 45),
    "Bsus4": ([47, 52, 54, 59], 35),
    "B": ([47, 51, 54, 59], 35),
    "Em9": ([52, 59, 62, 66, 67], 40),
}
PROG = ["Em", "Cmaj7", "Am7", "Bsus4"]
MOTIF = [76, 71, 74, 69, 71, 67, 69, 64]  # E minor pentatonic, falling — the fleet's phrase
LAST_BAR = int(DUR / BAR) + 1
MARK, LAUNCH, FLEET, FEATURES, PHONE, END = (ACT_BAR[k] for k in ["mark", "launch", "fleet", "features", "companion", "end"])
LOCK = END + 1


def chord_at(n):
    if n >= LOCK:
        return "Em9"
    if n == LOCK - 1:
        return "B"
    return PROG[(n - MARK) % 4] if n >= MARK else "Em"


def swing(t16):
    """Position of 16th number `t16` in a bar, with a gentle 56% swing on the off-16ths."""
    base = t16 * BEAT / 4
    return base + (0.06 * BEAT / 4 * 2 if t16 % 2 else 0)


# ---- Voices
def claude_voice(f, dur=0.9):
    t = t_(dur)
    s = np.sin(2 * np.pi * f * t + 1.6 * np.exp(-t / 0.25) * np.sin(2 * np.pi * f * 2.0 * t))
    s += 0.35 * np.sin(2 * np.pi * f / 2 * t)
    return s * expdecay(dur, 0.45, a=0.004)


def codex_voice(f, dur=0.7):
    t = t_(dur)
    s = np.sin(2 * np.pi * f * t) + 0.45 * np.sin(2 * np.pi * f * 2.003 * t) * np.exp(-t / 0.12)
    s += 0.25 * np.sin(2 * np.pi * f * 3.011 * t) * np.exp(-t / 0.06)
    return s * expdecay(dur, 0.3, a=0.002)


def opencode_voice(f, dur=0.22):
    s = saw(f, dur) - saw(f * 1.004, dur)  # a hollow, square-ish pulse
    return sweep(s, "low", 3200, 500) * env(dur, a=0.003, d=0.08, s=0.35, r=0.03)


VOICES = [claude_voice, codex_voice, opencode_voice]


# ---- Kit and effects
def click(start, gain=1.0, pitch=2400):
    s = filt(noise(0.012), "band", [pitch * 0.6, pitch * 1.6]) * expdecay(0.012, 0.002)
    s = layer(s, np.zeros(int(0.03 * SR)), 0.3 * sine(pitch, 0.02) * expdecay(0.02, 0.004))
    add("sfx", start, s, gain=0.4 * gain)


def thock(start, gain=1.0, bus="sfx"):
    s = layer(sine(170, 0.08) * expdecay(0.08, 0.02), filt(noise(0.02), "band", [1500, 4000]) * expdecay(0.02, 0.003) * 0.5)
    add(bus, start, s, gain=0.45 * gain)


def whoosh(start, dur=0.4, gain=1.0, up=True, pan=0.0):
    n = noise(dur)
    s = sweep(n, "low", 400, 7000) if up else sweep(n, "low", 7000, 400)
    s = filt(s, "high", 250) * np.sin(np.linspace(0, np.pi, len(s))) ** 2
    add("sfx", start, s, pan=pan, gain=0.2 * gain)


def riser(start, end, gain=1.0):
    d = end - start
    add("sfx", start, filt(sweep(noise(d), "low", 300, 9000), "high", 200) * np.linspace(0, 1, int(d * SR)) ** 2.5, gain=0.16 * gain)


def suck(start, end, gain=1.0):
    d = end - start
    add("sfx", start, sweep(noise(d), "low", 8000, 200) * np.linspace(1, 0, int(d * SR)) ** 0.5, gain=0.22 * gain)


def ping(start, gain=1.0, root=76):
    """The film's signature: a tuned sonar pulse with a long tail and ping-pong echoes."""
    dur = 3.2
    t = t_(dur)
    f = hz(root) * (1 - 0.006 * (1 - np.exp(-t / 0.4)))
    body = np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.9, a=0.003)
    body += 0.25 * np.sin(2 * np.pi * hz(root - 12) * t) * expdecay(dur, 1.4)
    body += 0.08 * np.sin(2 * np.pi * hz(root) * 2.76 * t) * expdecay(dur, 0.2)
    add("ping", start, body, gain=0.34 * gain)


def boom(start, gain=1.0):
    dur = 1.8
    f = np.geomspace(80, 30, int(dur * SR))
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.5), gain=0.55 * gain)


def kick(start, gain=1.0):
    """The tile-landing thock over a short sub."""
    dur = 0.36
    f = 48 + 90 * np.exp(-t_(dur) / 0.025)
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.12, a=0.001), gain=0.62 * gain)
    thock(start, 0.45 * gain, bus="drums")
    kicks.append(start)


def tick(start, gain=1.0, pan=0.3):
    s = filt(noise(0.03), "band", [5000, 11000]) * expdecay(0.03, 0.007)
    add("drums", start, s, pan=pan, gain=0.13 * gain)


def rim(start, gain=1.0):
    s = layer(sine(820, 0.05) * expdecay(0.05, 0.01) * 0.5, filt(noise(0.05), "band", [1800, 5000]) * expdecay(0.05, 0.012))
    add("drums", start, s, pan=-0.15, gain=0.24 * gain)


def tom(start, gain=1.0):
    f = np.geomspace(140, 70, int(0.4 * SR))
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(0.4, 0.12), pan=0.2, gain=0.4 * gain)


kicks = []

# ---- 1 · Scatter: the phasing cloud.
add("sfx", 0, sweep(noise(0.45), "low", 6000, 300) * np.linspace(1, 0, int(0.45 * SR)) ** 1.5, gain=0.22)
drone_d = one("implode") - bar(1, 1)
drone = filt(saw(hz(28), drone_d) + saw(hz(28.05), drone_d), "low", 180) * np.linspace(0, 1, int(drone_d * SR)) ** 1.5
add("music", bar(1, 1), drone, gain=0.14)
for k, start in enumerate(CUE["scatterPops"][:11]):
    voice = VOICES[k % 3]
    rate = 1 + (0.021 * (k % 5 + 1)) * (1 if k % 2 else -1)  # each window runs at its own tempo
    step = BEAT / 4 / rate * (2 if k % 3 == 2 else 1)
    cell = [MOTIF[(k + j) % 8] - (12 if k % 3 == 2 else 0) + [0, 0, 12, -12, 0][k % 5] for j in range(4 + k % 3)]
    pan = float(RNG.uniform(-0.85, 0.85))
    j, t0 = 0, start
    while t0 < one("implode"):
        rise = min(1, (t0 - start) / 1.5)
        add("music", t0, voice(hz(cell[j % len(cell)]), 0.5 if voice is claude_voice else 0.35), pan=pan, gain=(0.05 + 0.04 * rise))
        t0 += step
        j += 1
for i, st in enumerate(CUE["scatterPops"]):
    if i:
        whoosh(st - 0.2, 0.22, gain=0.4, up=False, pan=float(RNG.uniform(-0.6, 0.6)))
riser(one("rain"), one("implode"))
boom(one("chaos"), 0.7)
add("sfx", one("chaos"), filt(noise(0.35), "band", [600, 5000]) * expdecay(0.35, 0.06), gain=0.3)
for k in range(3):
    add("sfx", one("waiting") + k * BEAT / 2, codex_voice(hz(83), 0.4), pan=0.3, gain=0.12)
suck(one("implode"), one("silence"))

# ---- 2 · Mark: every voice snaps into phase on one downbeat.
ping(one("drop1"))
boom(one("drop1"))
for v, voice in enumerate(VOICES):
    for m in (64, 71, 76):
        add("music", one("drop1"), voice(hz(m - 12 * (v == 2)), 1.6 if v < 2 else 0.4), pan=-0.5 + 0.5 * v, gain=0.07)
for j in range(16):  # the phrase, now in time: all three voices on the same 16ths
    st = one("reveal") + j * BEAT / 4
    add("music", st, claude_voice(hz(MOTIF[j % 8]), 0.6), pan=-0.35, gain=0.055)
    if j % 2 == 0:
        add("music", st, codex_voice(hz(MOTIF[(j + 4) % 8] + 12), 0.5), pan=0.35, gain=0.04)
whoosh(one("hull"), 0.3, gain=0.5, pan=-0.3)
add("sfx", one("sail") + 0.2, claude_voice(hz(64), 1.2), pan=-0.3, gain=0.12)
whoosh(one("toApp"), 0.9, gain=0.8, up=False)

# ---- Pad under everything from the mark on.
for n in range(MARK, LOCK + 1):
    notes, _ = CHORDS[chord_at(n)]
    dur = BAR + 0.6 if n < LOCK else DUR - bar(LOCK) + 0.5
    for k, m in enumerate(notes):
        for det, pan in [(-0.07, -0.6), (0.07, 0.6)]:
            s = filt(saw(hz(m + det), dur), "low", 1100 if n < FLEET else 1800)
            add("pad", bar(n) - 0.05, s * env(dur, a=0.5, d=1.2, s=0.8, r=0.9), pan=pan * (0.3 + 0.2 * k / len(notes)), gain=0.042)

# ---- 3 · Launch: a ticking pulse, a click per letter, ↩, the shutter.
for n in range(LAUNCH, FLEET):
    for e in range(16):
        tick(bar(n) + swing(e), 0.8 if e % 4 == 2 else 0.35)
    _, root = CHORDS[chord_at(n)]
    for e in (0, 3, 6, 8, 11, 14):
        s = filt(saw(hz(root + 12), 0.18) * 0.5 + sine(hz(root + 12), 0.18), "low", 700)
        add("music", bar(n) + swing(e), s * env(0.18, a=0.004, d=0.08, s=0.2, r=0.03), gain=0.22)
whoosh(one("launcherLift"), 0.7, gain=0.8)
for k in range(48):
    st = one("typeFrom") + (one("typeTo") - one("typeFrom")) * (k + 1) / 48
    click(st, 0.26 + 0.1 * RNG.random(), pitch=float(2600 + 900 * RNG.random()))
click(one("agentPick"), 0.5, pitch=3000)
thock(one("launchKey"), 1.3)
click(one("launchKey"), 0.8)
riser(one("shutter") - 0.3, bar(FLEET), gain=1.2)
suck(one("shutter"), bar(FLEET), gain=0.6)

# ---- 4 · Fleet: the drop; each landing tile brings its agent's voice in.
ping(one("drop2"), 0.6, root=71)
boom(one("drop2"), 1.1)
LAND_AGENT = [0, 1, 2, 0, 0, 1]  # claude, codex, opencode, claude, claude, codex
for k, st in enumerate(CUE["landings"]):
    thock(st, 1.0)
    add("music", st, VOICES[LAND_AGENT[k]](hz([64, 71, 67, 74, 76, 83][k] - 12 * (LAND_AGENT[k] == 2))), pan=-0.6 + 0.24 * k, gain=0.1)
whoosh(one("straighten"), 0.9, gain=0.7)

# ---- The groove: fleet through features; half-time for the phone; a build into the fold.
half_time = range(PHONE, PHONE + 2)  # the phone rises in half time; the answers bring the groove back
for n in range(FLEET, LOCK):
    notes, root = CHORDS[chord_at(n)]
    sparse = n in half_time
    for beat in range(4):
        if sparse and beat % 2:
            continue
        kick(bar(n, beat), 1.0 if not sparse else 0.8)
        if not sparse and beat in (1, 3):
            rim(bar(n, beat))
    for e in range(16):
        if sparse and e % 2:
            continue
        tick(bar(n) + swing(e), 0.9 if e % 4 == 2 else 0.4)
    # OpenCode: the bass line, on a syncopated 16th pattern.
    for e, off in [(0, 0), (3, 0), (6, 12), (8, 0), (10, 7), (14, 12)]:
        if sparse and e not in (0, 8):
            continue
        add("music", bar(n) + swing(e), opencode_voice(hz(root + off), 0.2), gain=0.2)
    # Claude: dotted-8th bells across the bar (a 3-against-4 figure).
    for k in range(5):
        m = notes[(k + n) % len(notes)] + 12
        add("music", bar(n) + k * 3 * BEAT / 4, claude_voice(hz(m), 0.8), pan=-0.4, gain=0.07 if not sparse else 0.05)
    # Codex: 16th glass figure over the top from the second feature on.
    if n >= FEATURES + 2 and not sparse:
        for e in range(16):
            if e % 4 == 3:
                continue
            m = notes[(e * 2) % len(notes)] + 24
            add("music", bar(n) + swing(e), codex_voice(hz(m), 0.3), pan=0.45, gain=0.032 * (1.3 if e % 4 == 0 else 1))
for k in range(16):
    rim(bar(LOCK - 1, 2) + k * BEAT / 8, 0.3 + 0.8 * k / 16)

# ---- 5 · Features.
for st in CUE["feature"]:
    whoosh(st - 0.15, 0.45, gain=0.8, pan=0.4)
add("sfx", one("permission"), codex_voice(hz(83), 0.5), pan=0.3, gain=0.12)
add("sfx", one("permission") + BEAT / 2, codex_voice(hz(79), 0.5), pan=0.3, gain=0.12)
thock(one("keyPress"), 1.1)
add("sfx", one("approved"), claude_voice(hz(76), 1.0), pan=0.3, gain=0.14)
add("sfx", one("approved") + BEAT / 4, claude_voice(hz(83), 1.0), pan=0.3, gain=0.12)
for k, st in enumerate(CUE["forks"]):
    add("sfx", st, VOICES[k % 3](hz([64, 67, 71, 74][k])), pan=-0.3 + 0.2 * k, gain=0.12)
for k, st in enumerate(CUE["commits"]):
    add("sfx", st, codex_voice(hz([88, 83, 86, 81][k % 4]), 0.25), pan=float(RNG.uniform(-0.2, 0.8)), gain=0.06)
for k, st in enumerate(CUE["merges"]):
    for m in (64, 71, 76):
        add("sfx", st + 0.2, claude_voice(hz(m + [0, 3, 5, 7][k]), 1.0), pan=0.5 - k * 0.2, gain=0.05)
# The handoff: Claude states the phrase, Codex answers it as each line lands on its side.
click(one("chipOpen"), 0.9, pitch=1800)
for j in range(4):
    add("sfx", one("chipOpen") + j * BEAT / 4, claude_voice(hz(MOTIF[j]), 0.6), pan=-0.4, gain=0.1)
click(one("chipPick"), 0.9, pitch=2600)
whoosh(one("handoff"), 0.35, gain=0.6, pan=0.5)
for k, st in enumerate(CUE["flights"]):
    whoosh(st, 0.3, gain=0.45, pan=-0.4 + 0.18 * k)
    add("sfx", st + 18 / FPS, codex_voice(hz(MOTIF[k % 8] + 12), 0.5), pan=0.5, gain=0.1)
for j in range(4):
    add("sfx", one("resume") + j * BEAT / 4, codex_voice(hz(MOTIF[4 + j] + 12), 0.5), pan=0.5, gain=0.09)
for st in CUE["boardMoves"]:
    whoosh(st, 0.4, gain=0.55, pan=0.4)
    tom(st + 30 / FPS, 0.8)
for k, st in enumerate(CUE["diffLines"]):
    add("sfx", st, codex_voice(hz([76, 79, 81, 83, 86, 88, 91, 93][k]), 0.2), pan=0.5, gain=0.045)
for j, m in enumerate([64, 71, 76, 83]):
    add("sfx", one("merge") + j * BEAT / 4, claude_voice(hz(m), 1.2), pan=0.3, gain=0.12)

if "transcoded" in CUE:  # the handoff's "0 tokens" chip
    for j, m in enumerate([76, 83, 88]):
        add("sfx", one("transcoded") + j * BEAT / 4, codex_voice(hz(m), 0.6), pan=0.4, gain=0.09)

# ---- 5b · Tour: the window, screen by screen.
if "tourHome" in CUE:
    whoosh(one("tourHome") - 0.3, 0.8, gain=0.8, up=False)
    for k, st in enumerate(CUE["homePops"]):
        add("sfx", st, codex_voice(hz([76, 79, 81, 83, 86][k]), 0.3), pan=-0.3 + 0.1 * k, gain=0.06)
    whoosh(CUE["homeScroll"][0], CUE["homeScroll"][1] - CUE["homeScroll"][0], gain=0.35, up=False)
    for k, st in enumerate(CUE["homeWidgets"]):
        add("sfx", st, claude_voice(hz([64, 67, 71, 74, 76][k] + 12), 0.5), pan=0.3 - 0.1 * k, gain=0.06)
    thock(one("paletteKey"), 1.1)
    click(one("paletteKey"), 0.7, pitch=2200)
    whoosh(one("paletteOpen"), 0.25, gain=0.4, pan=0.2)
    for k in range(5):
        st = one("paletteTypeFrom") + (one("paletteTypeTo") - one("paletteTypeFrom")) * k / 5
        click(st, 0.3 + 0.1 * RNG.random(), pitch=float(2600 + 900 * RNG.random()))
    thock(one("paletteEnter"), 1.2)
    whoosh(one("tourGraph") - 0.1, 0.4, gain=0.6, pan=0.4)
    for k, st in enumerate(CUE["graphCommits"]):
        voice = claude_voice if k % 2 else codex_voice
        add("sfx", st, voice(hz(MOTIF[k % 8] + 12), 0.4), pan=0.4 - 0.06 * k, gain=0.05)
    thock(one("settingsKey"), 1.1)
    click(one("settingsKey"), 0.7, pitch=2200)
    whoosh(one("tourSettings"), 0.5, gain=0.6)
    click(one("pairClick"), 0.9, pitch=1800)
    whoosh(one("sheetIn"), 0.3, gain=0.5, up=False)
    riser(one("qrDraw"), one("paired"), gain=0.8)
    for j, m in enumerate([71, 76, 83]):  # paired: the receipt's chime
        add("sfx", one("paired") + j * BEAT / 4, claude_voice(hz(m), 1.0), pan=0.2, gain=0.1)
    suck(one("qrPush"), one("phoneIn"), gain=0.8)

# ---- 6 · Companion.
whoosh(one("phoneIn"), 0.8, gain=0.9)
add("sfx", one("phoneAlert"), codex_voice(hz(88), 0.6), pan=0.5, gain=0.14)
add("sfx", one("phoneAlert") + 0.1, codex_voice(hz(95), 0.6), pan=0.5, gain=0.12)
whoosh(one("openCard"), 0.3, gain=0.5, pan=0.5)
click(one("tap"), 1.0, pitch=1500)
thock(one("tap"), 0.6)
for j, m in enumerate([71, 76, 83]):
    add("sfx", one("resumed") + j * BEAT / 4, claude_voice(hz(m), 1.0), pan=0.5, gain=0.1)

# Each answer on the phone: a tap, the dot's flight across, and a landing ping on the Mac.
for tap_cue, land_cue, root in [("tap", "resumed", 76), ("qSubmit", "qAnswered", 79), ("pApprove", "pApproved", 83)]:
    if tap_cue not in CUE:
        continue
    whoosh(one(tap_cue) + 0.05, one(land_cue) - one(tap_cue), gain=0.45, pan=-0.3)
    ping(one(land_cue), 0.35, root=root)
if "qPush" in CUE:
    for cue in ("qPush", "pPush"):
        whoosh(one(cue) - 0.1, 0.35, gain=0.5, pan=0.4)
    click(one("qPick"), 0.7, pitch=1500)
    for cue in ("qSubmit", "pApprove"):
        click(one(cue), 1.0, pitch=1500)
        thock(one(cue), 0.6)

# ---- 7 · Formation: every voice on the phrase together, then the lockup.
whoosh(one("pullBack"), 1.3, gain=1.0, up=False)
for j in range(8):
    st = one("wave") + j * BEAT / 4
    for v, voice in enumerate(VOICES):
        add("music", st, voice(hz(MOTIF[j] - 12 * (v == 2)), 0.5 if v < 2 else 0.2), pan=-0.5 + 0.5 * v, gain=0.06)
riser(one("wave"), one("drop3"), gain=1.1)
suck(one("drop3") - 0.5, one("drop3"), gain=0.7)
ping(one("drop3"))
boom(one("drop3"), 1.2)
for v, voice in enumerate(VOICES):
    for m in (64, 71, 74, 78, 79):
        add("music", one("drop3"), voice(hz(m - 12 * (v == 2)), 2.2 if v < 2 else 0.5), pan=-0.5 + 0.5 * v, gain=0.05)
for j in range(8):  # the tagline: the whole phrase, slowly, in formation
    st = one("tagline") + j * BEAT / 2
    add("music", st, claude_voice(hz(MOTIF[7 - j] + 0), 1.0), pan=-0.3, gain=0.07)
    add("music", st, codex_voice(hz(MOTIF[7 - j] + 12), 0.8), pan=0.3, gain=0.05)
whoosh(one("lockup"), 0.6, gain=0.6)
add("sfx", one("lockup") + 0.6, claude_voice(hz(64), 1.6), pan=-0.3, gain=0.14)
ping(one("finalPing"), 0.75)

