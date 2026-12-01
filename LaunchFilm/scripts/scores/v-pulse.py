"""Pulse: a driving 128 BPM electronic track in D# minor (i - VI - III - VII), written for the
"pulse" spot. Four-on-the-floor kick, a rolling off-beat bass with chromatic pickups ducked under
the kick, syncopated chord stabs and a plucked arp. Filtered intro, a drop on the lockup, a
half-time breakdown under the phone, a build, and a brighter final drop on the formation."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())

DROP, FLEET, BREAK, BUILD, FINALE = 3, 4, 12, 15, 16
END = int(round(DUR / BAR)) + 1
STOP = cue_bar("finalPing")  # the drums stop on the final ping; the last chord rings out

# D#m - B - F# - C#: roots for the bass, voicings for stabs and pads.
ROOTS = [39, 35, 42, 37]
CHORDS = [[63, 66, 70], [59, 63, 66], [61, 66, 70], [61, 65, 68]]


def chord(n):
    return CHORDS[(n - 1) % 4]


def root(n):
    return ROOTS[(n - 1) % 4]


def s16(n, k):
    return bar(n) + k * BEAT / 4


# ---- Instruments
def rolling_bass(start, midi, dur=0.11, bright=1100, gain=0.24):
    s = saw(hz(midi), dur) + 0.6 * saw(hz(midi) * 1.006, dur) + 0.8 * sine(hz(midi - 12), dur)
    s = np.tanh(1.6 * filt(s, "low", bright))
    add("music", start, s * env(dur, a=0.003, d=0.06, s=0.55, r=0.03), gain=gain)


def stab(start, notes, dur=0.14, bright=2600, gain=0.07, pan=0.0):
    s = sum(saw(hz(m), dur) + saw(hz(m) * 1.005, dur) for m in notes)
    s = filt(s, "band", [250, bright])
    add("music", start, s * env(dur, a=0.002, d=0.07, s=0.3, r=0.04), pan=pan, gain=gain)


def arp(n, bright=4200, gain=0.05, octave=24):
    notes = chord(n)
    for k in range(16):
        m = notes[[0, 1, 2, 1][k % 4]] + octave + (12 if k in (6, 14) else 0)
        add("music", s16(n, k), pluck(hz(m), 0.22, bright=bright, tau=0.09), pan=0.35 if k % 2 else -0.35, gain=gain)


def crash(start, gain=1.0):
    d = 2.4
    add("drums", start, filt(noise(d), "high", 4500) * expdecay(d, 0.7), pan=0.1, gain=0.16 * gain)


def snare(start, gain=1.0):
    s = layer(filt(noise(0.16), "band", [1200, 6000]) * expdecay(0.16, 0.05), sine(190, 0.08) * expdecay(0.08, 0.025) * 0.6)
    add("drums", start, s, pan=-0.05, gain=0.2 * gain)


def groove(n, full=True, bright=1100):
    """One bar of the main groove."""
    for b in range(4):
        kick(bar(n, b), 1.0)
        hat(bar(n, b + 0.5), 0.9, open_=True)
    for b in (1, 3):
        clap(bar(n, b), 1.0)
    for k in range(16):
        if k % 2:
            hat(s16(n, k), 0.55 if k % 4 == 3 else 0.35, pan=-0.25)
    r = root(n)
    for k in (2, 3, 6, 7, 10, 11, 14):
        rolling_bass(s16(n, k), r, bright=bright)
    # A chromatic pickup into the next bar's root, like the reference's moving bass.
    nxt = root(n + 1)
    rolling_bass(s16(n, 15), nxt - 1 if nxt > r else nxt + 1, bright=bright)
    if full:
        for k, pan in zip((3, 6, 10, 13), (-0.3, 0.3, -0.2, 0.2)):
            stab(s16(n, k), chord(n), pan=pan)


# ---- 1 · Intro: the dot keeps time; the filter opens over two bars.
for n in (1, 2):
    for b in range(4):
        kick(bar(n, b), 0.55 + 0.2 * (n - 1))
    r = root(n)
    for k in (2, 3, 6, 7, 10, 11, 14, 15):
        rolling_bass(s16(n, k), r, bright=260 + 520 * ((n - 1) * 16 + k) / 32, gain=0.2)
    if n == 2:
        for k in range(16):
            if k % 2:
                hat(s16(n, k), 0.3, pan=-0.2)
pad(0, [51, 58, 63, 66], 2 * BAR, gain=0.03, bright=900, attack=1.5)
for k, st in enumerate(CUE["windowPops"]):
    thock(st, 0.7)
    add("sfx", st, pluck(hz([75, 78, 82, 85, 87, 90, 94, 97][k]), 0.25, bright=5000, tau=0.08), pan=-0.6 + 0.17 * k, gain=0.05)
riser(bar(2), bar(DROP), gain=1.2)
for k in range(8):  # the snare roll into the drop
    snare(bar(2, 2) + k * BEAT / 4, 0.3 + 0.7 * k / 8)
suck(c("implode"), bar(DROP) - 0.02, gain=0.8)

# ---- 2 · Drop on the lockup, then the groove under the fleet and the features.
crash(bar(DROP))
boom(bar(DROP), 1.2)
ping(bar(DROP), 0.8, root=75)
for n in range(DROP, BREAK):
    groove(n, full=n >= FLEET)
    pad(bar(n), [m - 12 for m in chord(n)], BAR + 0.2, gain=0.022, bright=1400, attack=0.3)
    if n >= FLEET + 4:  # the second half of the features gets the arp
        arp(n, bright=3000, gain=0.035)

# Scene cuts: a reversed whoosh into each downbeat.
for st in CUE["scenes"][2:]:
    whoosh(st - 0.32, 0.32, gain=0.6, up=True, pan=0.2)
for k, st in enumerate(CUE["landings"]):
    thock(st, 0.9)
thock(c("keyPress"), 1.3)
add("sfx", c("approved"), bell(hz(87), 1.0), pan=0.3, gain=0.07)
for k, st in enumerate(CUE["forks"]):
    add("sfx", st, pluck(hz([75, 78, 82, 87][k]), 0.4, bright=4500, tau=0.15), pan=0.4, gain=0.06)
for k, st in enumerate(CUE["merges"]):
    add("sfx", st + 0.15, bell(hz([82, 85, 87, 90][k]), 0.8), pan=0.3, gain=0.05)
click(c("chipOpen"), 0.8, pitch=1800)
click(c("chipPick"), 0.9, pitch=2600)
for k, st in enumerate(CUE["flights"]):
    whoosh(st, 0.22, gain=0.3, pan=-0.4 + 0.16 * k)
for j, m in enumerate([82, 87, 94]):  # "0 tokens"
    add("sfx", c("transcoded") + j * BEAT / 4, bell(hz(m), 0.8), pan=0.4, gain=0.06)

# ---- 3 · Breakdown under the phone: no kick or bass, half-time clap, the arp behind a filter.
suck(bar(BREAK) - 0.4, bar(BREAK), gain=0.6)
for n in range(BREAK, BUILD):
    pad(bar(n), [m - 12 for m in chord(n)] + [chord(n)[0]], BAR + 0.3, gain=0.04, bright=1800, attack=0.4)
    add("music", bar(n), sine(hz(root(n) - 12), BAR) * env(BAR, a=0.3, d=1, s=0.8, r=0.5), gain=0.12)
    clap(bar(n, 2), 0.8)
    arp(n, bright=1200 + 900 * (n - BREAK), gain=0.04)
add("sfx", c("phoneAlert"), bell(hz(94), 0.7), pan=0.5, gain=0.1)
add("sfx", c("phoneAlert") + 0.1, bell(hz(99), 0.7), pan=0.5, gain=0.08)
whoosh(c("openCard"), 0.3, gain=0.5, pan=0.5)
click(c("tap"), 1.0, pitch=1500)
thock(c("tap"), 0.7)
whoosh(c("tap") + 0.05, c("resumed") - c("tap"), gain=0.45, pan=-0.3)
ping(c("resumed"), 0.4, root=78)
for j, m in enumerate([75, 82, 87]):
    add("sfx", c("resumed") + j * BEAT / 4, bell(hz(m), 1.0), pan=-0.3, gain=0.07)

# ---- 4 · Build under the pull-back: kicks return, a snare roll tightens, then a breath.
riser(bar(BUILD - 1), bar(FINALE), gain=1.3)
for b in range(4):
    kick(bar(BUILD, b), 0.8)
for k in range(16):
    snare(s16(BUILD, k) if k < 8 else s16(BUILD, 8) + (k - 8) * BEAT / 8, 0.25 + 0.75 * k / 16)
for k in range(12):
    rolling_bass(s16(BUILD, k), root(BUILD), bright=400 + 60 * k, gain=0.18)
suck(bar(FINALE) - 0.45, bar(FINALE) - 0.03, gain=0.7)

# ---- 5 · Finale: the brightest drop, on the formation and the lockup.
crash(bar(FINALE), 1.2)
boom(bar(FINALE), 1.3)
ping(c("drop3"), 0.8, root=75)
for n in range(FINALE, STOP + 1):
    if n < STOP:
        groove(n, bright=1500)
        arp(n, bright=5200, gain=0.05)
        pad(bar(n), chord(n), BAR + 0.2, gain=0.03, bright=2400, attack=0.2)
    else:
        # The final ping lands on a beat of the last bar: one hit, then the chord rings out.
        hit = c("finalPing")
        for b in range(4):
            if bar(n, b) < hit:
                kick(bar(n, b), 1.0)
                hat(bar(n, b + 0.5), 0.8, open_=True)
        crash(hit, 0.9)
        kick(hit, 1.1)
        pad(hit, [51, 58, 63, 66, 70], DUR - hit + 0.5, gain=0.05, bright=2600, attack=0.05)
        add("music", hit, sine(hz(27), 2.5) * expdecay(2.5, 1.0), gain=0.3)
for j, m in enumerate([75, 78, 82, 87]):
    add("sfx", c("tagline") + j * BEAT / 2, bell(hz(m), 1.2), pan=-0.2 + 0.15 * j, gain=0.06)
whoosh(c("lockup"), 0.5, gain=0.6)
ping(c("finalPing"), 0.9, root=75)
