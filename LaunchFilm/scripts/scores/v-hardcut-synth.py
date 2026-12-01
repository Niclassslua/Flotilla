"""Hardcut: a hard 130 BPM product-commercial track in F# minor, modelled on the reference spot's
structure rather than its notes. A saturated 808 on F#1 that holds under each two-bar phrase,
glides between roots and drops out for the last beat of every phrase; syncopated pitch-drop kicks
on dotted quarters with doubles; a half-time snare; fast hats with rolls; a plucked riff with a
higher answer. The opening is three hits with dead silence between them, there is a breakdown
with held chords and the hats still ticking, and one more dead stop before the final drop."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())

TARGET_LUFS = -11  # mixed hot, like the genre

DROP, BREAK, BUILD, FINALE = cue_bar("drop"), 13, 15, cue_bar("finale")
HIT = c("finalHit")
KICKS = CUE["kicks"]

# Phrase roots for the 808 (one per two bars): F#, F#, A, E, staying near the reference's 46 Hz.
ROOTS = [30, 30, 33, 28]
CHORDS = {30: [54, 57, 61, 64], 33: [57, 61, 64, 68], 28: [52, 56, 59, 64]}  # F#m7, Amaj7, E6


def phrase_root(n):
    """Root of the phrase bar n belongs to (phrases start on odd bars)."""
    return ROOTS[((n - 1) // 2) % 4]


def s16(n, k):
    return bar(n) + k * BEAT / 4


# ---- Instruments
def boom808(start, midi, dur, gain=0.5, glide_to=None, glide_from=0.75, drive=2.6):
    """The hard bass: a sine 808 driven into saturation, so its 2nd and 3rd harmonics carry it on
    small speakers; optionally gliding to another note over the last part of the note."""
    n = int(dur * SR)
    f = np.full(n, hz(midi))
    if glide_to is not None:
        g0 = int(glide_from * n)
        f[g0:] = np.geomspace(hz(midi), hz(glide_to), n - g0)
    f = f * (1 + 0.6 * np.exp(-t_(dur) / 0.012))  # a short pitch punch at the start
    s = np.sin(2 * np.pi * np.cumsum(f) / SR)
    # Asymmetric saturation: a bias before the tanh adds the 2nd harmonic (92 Hz on F#1) as well
    # as the 3rd, which is what makes the reference's bass read as "hard" on small speakers.
    bias = 0.35
    s = np.tanh(drive * (s + bias)) - np.tanh(drive * bias)
    s = filt(s - s.mean(), "high", 34)
    s = filt(s, "low", 700) / (np.abs(s).max() + 1e-9)
    add("music", start, s * env(dur, a=0.004, d=0.4, s=0.85, r=0.06), gain=gain)


def hardkick(start, gain=1.0):
    """A punchy kick whose pitch falls from ~160 Hz into the sub: the curves in the reference."""
    dur = 0.38
    f = 50 + 95 * np.exp(-t_(dur) / 0.016)
    body = np.tanh(1.8 * np.sin(2 * np.pi * np.cumsum(f) / SR)) * expdecay(dur, 0.14, a=0.001)
    body += 0.35 * np.sin(2 * np.pi * np.cumsum(2 * f) / SR) * expdecay(dur, 0.03)
    click_ = filt(noise(0.012), "band", [2000, 7000]) * expdecay(0.012, 0.002)
    add("drums", start, layer(body, click_ * 0.5), gain=0.7 * gain)
    kicks.append(start)


def snare(start, gain=1.0):
    s = layer(filt(noise(0.22), "band", [1500, 8000]) * expdecay(0.22, 0.07),
              np.tanh(2 * sine(200, 0.12)) * expdecay(0.12, 0.03) * 0.8)
    add("drums", start, s, pan=-0.05, gain=0.3 * gain)
    clap(start, 0.6 * gain)


def tick(start, gain=1.0, pan=0.2):
    add("drums", start, filt(noise(0.045), "band", [6000, 10500]) * expdecay(0.045, 0.01), pan=pan, gain=0.17 * gain)


def lead(start, midi, dur=0.3, gain=0.075, pan=0.0, bright=5000):
    s = saw(hz(midi), dur) + 0.7 * saw(hz(midi) * 1.005, dur) + 0.5 * sine(hz(midi) / 2, dur)
    s = filt(s, "low", bright) * env(dur, a=0.003, d=0.12, s=0.45, r=0.08)
    add("music", start, s, pan=pan, gain=gain)


def chords(n, root, gain=0.055):
    """The dense mid layer: the phrase chord on a syncopated eighth pattern, an octave up."""
    for k in (0, 3, 6, 8, 11, 14):
        for m in CHORDS[root]:
            add("music", s16(n, k), filt(saw(hz(m), 0.26) + saw(hz(m) * 1.006, 0.26) + saw(hz(m + 12), 0.26), "low", 2000)
                * env(0.26, a=0.004, d=0.1, s=0.5, r=0.06), pan=-0.3 if k % 2 else 0.3, gain=gain)


def crash(start, gain=1.0):
    d = 2.6
    add("drums", start, filt(noise(d), "band", [3500, 9000]) * expdecay(d, 0.55), pan=0.1, gain=0.11 * gain)


def impact(start, midi=30, gain=1.0, ring=0.42):
    """A cold-open hit: kick, 808, a chord stab and a crash, all at once, then nothing."""
    hardkick(start, 1.2 * gain)
    boom808(start, midi, ring, gain=0.55 * gain)
    for m in CHORDS[30]:
        for o in (0, 12):
            add("music", start, filt(saw(hz(m + o), ring) + saw(hz(m + o) * 1.006, ring), "low", 2200) * env(ring, a=0.002, d=0.15, s=0.6, r=0.05), gain=0.05 * gain)
    crash(start, 0.7 * gain)
    snare(start, 0.6 * gain)


# The riff: two bars of plucked 16ths in F# minor, and an answer an octave and a bit up.
RIFF = [(0, 78), (3, 81), (6, 83), (8, 85), (11, 83), (14, 81), (16, 78), (19, 81), (22, 76), (26, 73), (28, 76)]
ANSWER = [(4, 95), (7, 93), (12, 90), (20, 97), (23, 95), (28, 93)]


def riff(phrase_start_bar, transpose=0, answer=False, gain=0.075, bright=5000):
    for k, m in RIFF:
        lead(bar(phrase_start_bar) + k * BEAT / 4, m + transpose, gain=gain, pan=-0.25 if k % 8 < 4 else 0.25, bright=bright)
    if answer:
        for k, m in ANSWER:
            add("music", bar(phrase_start_bar) + k * BEAT / 4, bell(hz(m + transpose), 0.7, index=1.5), pan=0.4, gain=0.035)


def hats(n, gain=1.0, roll=False):
    for k in range(16):
        tick(s16(n, k), gain * (0.9 if k % 4 == 2 else 0.5 if k % 2 == 0 else 0.35), pan=0.25 if k % 2 else -0.15)
    if roll:  # a 32nd roll into the next phrase
        for k in range(8):
            tick(s16(n, 12) + k * BEAT / 8, gain * (0.4 + 0.08 * k), pan=-0.3 + 0.08 * k)


# ---- 1 · Cold open: hit, silence, hit, silence, hit, then the build.
for st, m in zip(CUE["openHits"], [30, 33, 30]):
    impact(st, m)
# Bar 2, after the third hit: the groove starts without its top, the riff filtered, into the stop.
boom808(bar(2, 0.5), 30, 2.5 * BEAT, gain=0.5)
for k in (2, 8):
    hardkick(s16(2, k), 0.9)
for k in range(2, 14):
    tick(s16(2, k), 0.35 + 0.04 * k)
for k, m in RIFF:
    if 2 <= k < 14:
        lead(s16(2, k), m, gain=0.05, bright=1600)
for k in range(6):
    snare(s16(2, 8) + k * BEAT / 4, 0.15 + 0.1 * k)

# ---- 2 · Drop and groove: 808 under each phrase, pitch-drop kicks on the shared kick grid.
crash(bar(DROP), 1.2)
boom(bar(DROP), 1.2)
for n in range(DROP, BREAK, 2):
    r = phrase_root(n)
    nxt = phrase_root(n + 2)
    # The 808 holds for the phrase minus its last beat, gliding toward the next root at the end.
    boom808(bar(n), r, 2 * BAR - BEAT, glide_to=nxt if nxt != r else r - 2, glide_from=0.85)
    riff(n, transpose=0 if r == 30 else (r - 30), answer=n >= DROP + 4, gain=0.085)
    for m in range(n, n + 2):
        snare(bar(m, 2))
        hats(m, roll=m == n + 1)
        chords(m, r)
for st in KICKS:
    if st < bar(BREAK):
        hardkick(st)

# Picture hits inside the groove.
for st in CUE["scenes"][1:7]:
    whoosh(st - 0.28, 0.28, gain=0.7, up=True, pan=0.2)
for j, m in enumerate([90, 90]):  # the permission alarm
    add("sfx", c("permissionAlert") + j * BEAT / 4, bell(hz(m), 0.5, index=3), pan=0.3, gain=0.09)
click(c("keycapIn"), 0.8, pitch=2600)
thock(c("keyPress"), 1.5)
crash(c("keyPress"), 0.5)
for k, st in enumerate(CUE["forks"]):
    add("sfx", st, pluck(hz([78, 81, 85, 90][k % 4]), 0.4, bright=5000, tau=0.15), pan=0.4, gain=0.06)
for k, st in enumerate(CUE["merges"]):
    add("sfx", st + 0.1, bell(hz([85, 88, 90, 93][k % 4]), 0.8), pan=0.3, gain=0.05)
whoosh(c("flip") - 0.1, 0.35, gain=0.9, up=False, pan=-0.2)
click(c("flip"), 1.0, pitch=1600)
for j, m in enumerate([85, 90, 97]):
    add("sfx", c("zeroTokens") + j * BEAT / 4, bell(hz(m), 0.8), pan=0.4, gain=0.06)

# ---- 3 · Breakdown under the phone: no kicks, held chords, the 808 sustained, hats still ticking.
suck(bar(BREAK) - 0.35, bar(BREAK), gain=0.6)
for n in range(BREAK, BUILD):
    r = phrase_root(n)
    pad(bar(n), CHORDS[r], BAR + 0.3, gain=0.045, bright=1800, attack=0.25)
    boom808(bar(n), r, BAR, gain=0.32, drive=1.6)
    hats(n, gain=0.7)
    if n == BREAK:
        riff(n, gain=0.035, bright=1500)
add("sfx", c("phoneAlert"), bell(hz(97), 0.7), pan=0.5, gain=0.1)
add("sfx", c("phoneAlert") + 0.1, bell(hz(102), 0.7), pan=0.5, gain=0.08)
click(c("tap"), 1.0, pitch=1500)
thock(c("tap"), 0.8)
ping(c("tap") + 0.15, 0.4, root=78)

# ---- 4 · Build: kicks on every beat then every eighth, a snare roll, the riff opening up; then
# the dead stop (gated in soundtrack.py) right before the final drop.
riser(bar(BUILD), bar(FINALE), gain=1.4)
boom808(bar(BUILD), 30, BAR * 0.85, gain=0.4, glide_to=42, glide_from=0.3)
for k in range(8):
    hardkick(bar(BUILD) + k * BEAT / 2, 0.6 + 0.05 * k)
for k in range(16):
    snare(s16(BUILD, k) if k < 8 else s16(BUILD, 8) + (k - 8) * BEAT / 8, 0.15 + 0.6 * k / 16)
riff(BUILD - 1, gain=0.05, bright=3000)
hats(BUILD, gain=0.9, roll=True)

# ---- 5 · Finale: the biggest hit, one bar of groove, the final hit and a long 808 ring-out.
crash(bar(FINALE), 1.4)
boom(bar(FINALE), 1.4)
ping(bar(FINALE), 0.8, root=78)
boom808(bar(FINALE), 30, HIT - bar(FINALE) - 0.05, gain=0.55)
riff(FINALE, answer=True, gain=0.07)
for st in KICKS:
    if bar(FINALE) <= st < HIT:
        hardkick(st, 1.05)
snare(bar(FINALE, 2))
hats(FINALE, roll=True)
impact(HIT, 30, gain=1.1, ring=0.6)
boom808(HIT, 30, DUR - HIT, gain=0.5, glide_to=18, glide_from=0.35)
pad(HIT, CHORDS[30], DUR - HIT, gain=0.05, bright=2600, attack=0.02)
ping(HIT, 0.9, root=78)
