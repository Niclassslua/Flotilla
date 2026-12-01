"""Sonar: the first score. D minor synth-pop around the sonar ping."""
# ---------------------------------------------------------------------------------------------
# Harmony: D minor, i – VI – III – VII from bar 4; a D pedal under the scatter; C (VII) leading
# into the lockup, which resolves on Dm(add9) and rings out.
CHORDS = {
    "Dm": ([50, 57, 62, 65], 38),
    "Bb": ([46, 53, 58, 62], 34),
    "F": ([53, 57, 60, 65], 41),
    "C": ([48, 55, 60, 64], 36),
    "Dm9": ([50, 57, 62, 64, 65], 38),
}
PROG = ["Dm", "Bb", "F", "C"]
LAST_BAR = int(DUR / BAR) + 1
MARK, LAUNCH, FLEET, PHONE, END = (ACT_BAR[k] for k in ["mark", "launch", "fleet", "companion", "end"])
LOCK = END + 1  # the fold and the lockup


def chord_at(n):
    if n >= LOCK:
        return "Dm9"
    if n == LOCK - 1:
        return "C"
    return PROG[(n - MARK) % 4] if n >= MARK else "Dm"


def click(start, gain=1.0, pitch=2400):
    s = filt(noise(0.012), "band", [pitch * 0.6, pitch * 1.6]) * expdecay(0.012, 0.002)
    s = layer(s, np.zeros(int(0.03 * SR)), 0.3 * sine(pitch, 0.02) * expdecay(0.02, 0.004))
    add("sfx", start, s, gain=0.4 * gain)


def thock(start, gain=1.0):
    s = layer(sine(170, 0.08) * expdecay(0.08, 0.02), filt(noise(0.02), "band", [1500, 4000]) * expdecay(0.02, 0.003) * 0.5)
    add("sfx", start, s, gain=0.45 * gain)


def chime(start, notes, gain=1.0, pan=0.2, gap=BEAT / 4):
    for k, m in enumerate(notes):
        add("sfx", start + k * gap, fm_bell(hz(m), 1.4, tau=0.5, index=2.2), pan=pan, gain=0.13 * gain)


def whoosh(start, dur=0.4, gain=1.0, up=True, pan=0.0):
    n = noise(dur)
    s = sweep(n, "low", 400, 7000) if up else sweep(n, "low", 7000, 400)
    s = filt(s, "high", 250) * np.sin(np.linspace(0, np.pi, len(s))) ** 2
    add("sfx", start, s, pan=pan, gain=0.2 * gain)


def riser(start, end, gain=1.0):
    d = end - start
    n = int(d * SR)
    add("sfx", start, filt(sweep(noise(d), "low", 300, 9000), "high", 200) * np.linspace(0, 1, n) ** 2.5, gain=0.16 * gain)


def suck(start, end, gain=1.0):
    d = end - start
    add("sfx", start, sweep(noise(d), "low", 8000, 200) * np.linspace(1, 0, int(d * SR)) ** 0.5, gain=0.22 * gain)


def ping(start, gain=1.0, root=74):
    """The film's signature: a tuned sonar pulse with a long tail and ping-pong echoes."""
    dur = 3.2
    t = t_(dur)
    f = hz(root) * (1 - 0.006 * (1 - np.exp(-t / 0.4)))
    body = np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.9, a=0.003)
    body += 0.25 * np.sin(2 * np.pi * hz(root - 12) * t) * expdecay(dur, 1.4)
    body += 0.08 * np.sin(2 * np.pi * hz(root) * 2.76 * t) * expdecay(dur, 0.2)
    add("ping", start, body, gain=0.34 * gain)


def boom(start, gain=1.0):
    dur = 1.6
    f = np.geomspace(90, 32, int(dur * SR))
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.45), gain=0.55 * gain)


def slam(start, gain=1.0):
    boom(start, 0.8 * gain)
    add("sfx", start, filt(noise(0.35), "band", [600, 5000]) * expdecay(0.35, 0.06), gain=0.35 * gain)


def kick(start, gain=1.0):
    dur = 0.4
    f = 45 + 110 * np.exp(-t_(dur) / 0.03)
    s = np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.14, a=0.001)
    s = layer(s, filt(noise(0.01), "high", 2000) * 0.25 * expdecay(0.01, 0.002))
    add("drums", start, s, gain=0.6 * gain)
    kicks.append(start)


def hat(start, gain=1.0, open_=False):
    dur = 0.2 if open_ else 0.05
    add("drums", start, filt(noise(dur), "high", 7000) * expdecay(dur, 0.06 if open_ else 0.012), pan=0.25, gain=0.12 * gain)


def clap(start, gain=1.0):
    s = np.zeros(int(0.25 * SR))
    for k, off in enumerate([0, 0.011, 0.022]):
        burst = filt(noise(0.2), "band", [900, 2600]) * expdecay(0.2, 0.05 if k == 2 else 0.008)
        i = int(off * SR)
        s[i:i + len(burst)] += burst[: len(s) - i]
    add("drums", start, s, pan=-0.1, gain=0.22 * gain)


kicks = []
PENTA = [62, 65, 67, 69, 72, 74, 77, 79, 81, 84]

# ---- Pad: detuned saws, slow attack, from the first drop to the end.
for n in range(MARK, LOCK + 1):
    notes, _ = CHORDS[chord_at(n)]
    dur = BAR + 0.6 if n < LOCK else DUR - bar(LOCK) + 0.5
    for k, m in enumerate(notes):
        for det, pan in [(-0.08, -0.6), (0.08, 0.6)]:
            s = filt(saw(hz(m + det), dur), "low", 1400 if n < FLEET else 2200)
            add("pad", bar(n) - 0.05, s * env(dur, a=0.35, d=1.0, s=0.8, r=0.9), pan=pan * (0.3 + 0.2 * k / len(notes)), gain=0.05)

# ---- 1 · Scatter: an iris swell, then a D pedal on 8ths opening up as the windows pile in.
add("sfx", 0, sweep(noise(0.45), "low", 6000, 300) * np.linspace(1, 0, int(0.45 * SR)) ** 1.5, gain=0.25)
for k in range(2):
    add("sfx", 26 / FPS + k * BEAT / 4, fm_bell(hz(86), 0.2, tau=0.04, index=0.6), gain=0.07)
for i in range(22):
    st = bar(1, 1) + i * BEAT / 2
    if st >= one("implode"):
        break
    prog = i / 22
    s = filt(saw(hz(38), 0.24) + 0.5 * saw(hz(50), 0.24), "low", 250 + 2400 * prog ** 2)
    add("music", st, s * env(0.24, a=0.004, d=0.09, s=0.3, r=0.04), gain=0.34)
for i, st in enumerate(CUE["scatterPops"]):
    m = PENTA[min(len(PENTA) - 1, i * len(PENTA) // len(CUE["scatterPops"]) + int(RNG.integers(0, 2)))]
    add("sfx", st, pluck(hz(m), 0.3, bright=6000, tau=0.08), pan=float(RNG.uniform(-0.8, 0.8)), gain=0.26)
    if i:
        whoosh(st - 0.2, 0.22, gain=0.45, up=False, pan=float(RNG.uniform(-0.6, 0.6)))
riser(one("rain"), one("implode"))
slam(one("chaos"))
for k in range(3):
    add("sfx", one("waiting") + k * BEAT / 2, fm_bell(hz(81), 0.4, tau=0.12, index=1.5), pan=0.3, gain=0.1)
suck(one("implode"), one("silence"))

# ---- 2 · Mark: the ping, the boom, the sail.
ping(one("drop1"))
boom(one("drop1"))
whoosh(one("hull"), 0.3, gain=0.5, pan=-0.3)
add("sfx", one("sail") + 0.2, pluck(hz(74), 0.6, bright=5000, tau=0.25), pan=-0.3, gain=0.2)
for k, m in enumerate([62, 69, 74, 77, 81]):
    add("music", one("reveal") + k * BEAT / 2, fm_bell(hz(m), 1.8, tau=0.9, index=2.0), pan=-0.4 + 0.2 * k, gain=0.1)
whoosh(one("toApp"), 0.9, gain=0.8, up=False)

# ---- 3 · Launch: soft pulse, the launcher lifting, a key click per letter, ↩, the shutter.
for n in range(LAUNCH, FLEET):
    _, root = CHORDS[chord_at(n)]
    for e in range(8):
        s = filt(saw(hz(root + 12), 0.2) * 0.5 + sine(hz(root), 0.2), "low", 600)
        add("music", bar(n, e / 2), s * env(0.2, a=0.004, d=0.1, s=0.3, r=0.03), gain=0.22)
    for e in range(8):
        hat(bar(n, e / 2), 0.35 if e % 2 else 0.2)
whoosh(one("launcherLift"), 0.7, gain=0.8)
goal_len = 48
for k in range(goal_len):
    st = one("typeFrom") + (one("typeTo") - one("typeFrom")) * (k + 1) / goal_len
    click(st, 0.28 + 0.1 * RNG.random(), pitch=float(2600 + 900 * RNG.random()))
click(one("agentPick"), 0.5, pitch=3000)
thock(one("launchKey"), 1.2)
click(one("launchKey"), 0.8)
riser(one("shutter") - 0.3, bar(8), gain=1.2)
suck(one("shutter"), bar(8), gain=0.6)

# ---- 4 · Fleet: the drop, six tiles landing, the camera straightening.
ping(one("drop2"), 0.6, root=69)
boom(one("drop2"), 1.1)
for k, st in enumerate(CUE["landings"]):
    thock(st, 0.9)
    add("sfx", st, pluck(hz([62, 65, 69, 72, 74, 77][k]), 0.5, bright=5000, tau=0.18), pan=-0.6 + 0.24 * k, gain=0.2)
whoosh(one("straighten"), 0.9, gain=0.7)

# ---- 5 · Features: one per bar, each swinging in on its hinge.
for st in CUE["feature"]:
    whoosh(st - 0.15, 0.45, gain=0.8, pan=0.4)
chime(one("permission"), [81, 77], gain=0.8, pan=0.3, gap=BEAT / 2)
thock(one("keyPress"), 1.1)
chime(one("approved"), [74, 81], gain=0.9, pan=0.3)
for k, st in enumerate(CUE["forks"]):
    add("sfx", st, pluck(hz([62, 65, 69, 72][k]), 0.5, bright=5000, tau=0.2), pan=-0.3 + 0.2 * k, gain=0.2)
for k, st in enumerate(CUE["commits"]):
    add("sfx", st, fm_bell(hz([86, 81, 84, 79][k % 4]), 0.25, tau=0.06, index=1.0), pan=float(RNG.uniform(-0.2, 0.8)), gain=0.1)
for k, st in enumerate(CUE["merges"]):
    for m in [62, 69, 74]:
        add("sfx", st + 0.2, fm_bell(hz(m + [0, 3, 5, 7][k]), 1.2, tau=0.5, index=1.4), pan=0.5 - k * 0.2, gain=0.07)
click(one("chipOpen"), 0.9, pitch=1800)
click(one("chipPick"), 0.9, pitch=2600)
whoosh(one("handoff"), 0.35, gain=0.6, pan=0.5)
for k, st in enumerate(CUE["flights"]):
    whoosh(st, 0.3, gain=0.5, pan=-0.4 + 0.18 * k)
    add("sfx", st + 18 / FPS, fm_bell(hz([74, 77, 81, 84, 86, 89][k]), 0.3, tau=0.07, index=0.8), pan=0.5, gain=0.07)
chime(one("resume"), [77, 81, 86], gain=0.8, pan=0.4)
for st in CUE["boardMoves"]:
    whoosh(st, 0.4, gain=0.6, pan=0.4)
    thock(st + 22 / FPS, 0.7)
for st in CUE["diffLines"]:
    add("sfx", st, fm_bell(hz(93), 0.12, tau=0.03, index=0.5), pan=0.5, gain=0.05)
chime(one("merge"), [74, 81, 86, 93], gain=1.0, pan=0.3, gap=BEAT / 4)

# ---- 6 · Companion: the phone rises, a notification, a push, a tap.
whoosh(one("phoneIn"), 0.8, gain=0.9)
chime(one("phoneAlert"), [86, 93], gain=1.1, pan=0.5, gap=0.1)
whoosh(one("openCard"), 0.3, gain=0.5, pan=0.5)
click(one("tap"), 1.0, pitch=1500)
thock(one("tap"), 0.6)
chime(one("resumed"), [74, 81, 86], gain=0.9, pan=0.5)

# ---- 7 · Formation: pull back, the wave, the fold, the lockup.
whoosh(one("pullBack"), 1.3, gain=1.0, up=False)
for k in range(8):
    add("sfx", one("wave") + k * 3.75 / FPS * 2, pluck(hz(PENTA[k] + 12), 0.25, bright=7000, tau=0.06), pan=-0.7 + 0.2 * k, gain=0.12)
riser(one("wave"), one("drop3"), gain=1.1)
suck(one("drop3") - 0.5, one("drop3"), gain=0.7)
ping(one("drop3"))
boom(one("drop3"), 1.2)
chime(one("tagline"), [74, 81, 86, 89], gain=0.6, gap=BEAT / 2)
whoosh(one("lockup"), 0.6, gain=0.6)
add("sfx", one("lockup") + 0.6, pluck(hz(74), 0.8, bright=5000, tau=0.3), pan=-0.3, gain=0.2)
ping(one("finalPing"), 0.75)

# ---- Groove: bass, arp and drums through the fleet and features; half-time for the phone;
# a build into the fold; nothing but pad and pings after the lockup.
half_time = range(PHONE, END)
for n in range(FLEET, LOCK):
    _, root = CHORDS[chord_at(n)]
    notes, _ = CHORDS[chord_at(n)]
    for beat in range(4):
        if n in half_time and beat % 2:
            continue
        kick(bar(n, beat), 1.0 if n < PHONE else 0.85)
        if n not in half_time and beat in (1, 3):
            clap(bar(n, beat))
    for e in range(8):
        hat(bar(n, e / 2), 1.0 if e % 2 else 0.5, open_=(e % 4 == 3))
    if n not in half_time:
        for e in range(16):
            if e % 2:
                hat(bar(n, e / 4), 0.35)
    for e in range(8):
        if n in half_time and e % 2:
            continue
        m = root + (12 if e % 4 == 3 else 0)
        dur = BEAT / 2 * 0.9
        s = filt(saw(hz(m), dur) * 0.7 + sine(hz(m), dur) * 0.6, "low", 1100)
        add("music", bar(n, e / 2), s * env(dur, a=0.004, d=0.12, s=0.5, r=0.03), gain=0.3)
    pattern = [notes[0] + 12, notes[1] + 12, notes[2] + 12, notes[-1] + 12, notes[2] + 24, notes[-1] + 12, notes[1] + 12, notes[2] + 12]
    for e in range(16):
        if n in half_time and e % 2:
            continue
        add("music", bar(n, e / 4), pluck(hz(pattern[e % 8]), 0.3, bright=5000, tau=0.09),
            pan=0.45 if e % 2 else -0.45, gain=0.1 * (0.8 if e % 4 else 1))
# Snare roll into the fold.
for k in range(16):
    clap(bar(LOCK - 1, 2) + k * BEAT / 8, 0.25 + 0.6 * k / 16)

