"""Vertical: a 120 BPM track in D minor (i - VI - III - VII), the main film's key, written for the
9:16 "vertical" cut. A ticking, filtered hook that piles up with the terminals and cuts to dead
silence on the implosion, a drop on the mark, the groove under the fleet and the features, a
the lockup dropping into the Mac window, a half-time breakdown under the phone, and a last drop on the formation that stops on the final ping."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())

DROP, FLEET, BREAK, FINALE = 4, 6, 12, 15
STOP = cue_bar("finalPing")  # the drums stop on the final ping; the last chord rings out

# Dm - Bb - F - C: roots for the bass, voicings for stabs and pads.
ROOTS = [38, 34, 41, 36]
CHORDS = [[62, 65, 69], [58, 62, 65], [60, 65, 69], [60, 64, 67]]


def chord(n):
    return CHORDS[(n - 1) % 4]


def root(n):
    return ROOTS[(n - 1) % 4]


def s16(n, k):
    return bar(n) + k * BEAT / 4


# ---- Instruments
def rolling_bass(start, midi, dur=0.12, bright=1000, gain=0.24):
    s = saw(hz(midi), dur) + 0.6 * saw(hz(midi) * 1.006, dur) + 0.8 * sine(hz(midi - 12), dur)
    s = np.tanh(1.6 * filt(s, "low", bright))
    add("music", start, s * env(dur, a=0.003, d=0.06, s=0.55, r=0.03), gain=gain)


def stab(start, notes, dur=0.15, bright=2600, gain=0.07, pan=0.0):
    s = sum(saw(hz(m), dur) + saw(hz(m) * 1.005, dur) for m in notes)
    s = filt(s, "band", [250, bright])
    add("music", start, s * env(dur, a=0.002, d=0.07, s=0.3, r=0.04), pan=pan, gain=gain)


def arp(n, bright=4200, gain=0.05, octave=24):
    notes = chord(n)
    for k in range(16):
        m = notes[[0, 1, 2, 1][k % 4]] + octave + (12 if k in (6, 14) else 0)
        add("music", s16(n, k), pluck(hz(m), 0.24, bright=bright, tau=0.1), pan=0.35 if k % 2 else -0.35, gain=gain)


def crash(start, gain=1.0):
    d = 2.4
    add("drums", start, filt(noise(d), "high", 4500) * expdecay(d, 0.7), pan=0.1, gain=0.16 * gain)


def snare(start, gain=1.0):
    s = layer(filt(noise(0.16), "band", [1200, 6000]) * expdecay(0.16, 0.05), sine(190, 0.08) * expdecay(0.08, 0.025) * 0.6)
    add("drums", start, s, pan=-0.05, gain=0.2 * gain)


def groove(n, full=True, bright=1000):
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
    nxt = root(n + 1)
    rolling_bass(s16(n, 15), nxt - 1 if nxt > r else nxt + 1, bright=bright)
    if full:
        for k, pan in zip((3, 6, 10, 13), (-0.3, 0.3, -0.2, 0.2)):
            stab(s16(n, k), chord(n), pan=pan)


# ---- 1 · Hook: one terminal ticks along, then they pile in and the filter opens with them.
pad(0, [50, 57, 62, 65], 3 * BAR, gain=0.03, bright=700, attack=1.2)
for k in range(8):  # bar 1: a lone clock, like a cursor blinking
    hat(bar(1, k / 2), 0.25 + 0.1 * (k % 2), pan=0.15)
for n in (2, 3):
    for b in range(4):
        kick(bar(n, b), 0.5 + 0.25 * (n - 2))
    r = root(n)
    for k in (2, 3, 6, 7, 10, 11, 14, 15):
        if n == 3 and k >= 12:
            break  # the implosion takes the last beat
        rolling_bass(s16(n, k), r, bright=240 + 600 * ((n - 2) * 16 + k) / 32, gain=0.2)
for k, st in enumerate(CUE["windowPops"]):
    thock(st, 0.7)
    add("sfx", st, pluck(hz([74, 77, 81, 84, 86, 89][k]), 0.25, bright=5000, tau=0.08), pan=-0.5 + 0.2 * k, gain=0.05)
boom(bar(2, 2), 0.7)  # "Six is chaos." slams in
crash(bar(2, 2), 0.6)
add("sfx", c("waiting"), bell(hz(81), 1.2), pan=0.2, gain=0.06)  # one window lights up
riser(bar(3), c("implode"), gain=0.9)
suck(c("implode"), c("silence"), gain=0.8)

# ---- 2 · Drop on the mark, then the groove under the fleet and the features.
crash(bar(DROP))
boom(bar(DROP), 1.2)
ping(bar(DROP), 0.8, root=74)
whoosh(c("toApp"), bar(FLEET) - c("toApp"), gain=0.7, pan=-0.2)  # the lockup drops into the window
for n in range(DROP, BREAK):
    groove(n, full=n >= FLEET)
    pad(bar(n), [m - 12 for m in chord(n)], BAR + 0.2, gain=0.022, bright=1400, attack=0.3)
    if n >= FLEET + 2:  # the features get the arp
        arp(n, bright=3000, gain=0.035)

for st in CUE["scenes"][2:]:
    whoosh(st - 0.3, 0.3, gain=0.6, up=True, pan=0.2)
for st in CUE["landings"]:
    thock(st, 0.9)
add("sfx", c("fleetAsk"), bell(hz(86), 0.8), pan=-0.3, gain=0.06)
thock(c("keyPress"), 1.3)
add("sfx", c("approved"), bell(hz(86), 1.0), pan=0.3, gain=0.07)
click(c("chipOpen"), 0.8, pitch=1800)
click(c("chipPick"), 0.9, pitch=2600)
for k, st in enumerate(CUE["flights"]):
    whoosh(st, 0.22, gain=0.3, pan=-0.4 + 0.16 * k)
for j, m in enumerate([81, 86, 93]):  # "0 tokens"
    add("sfx", c("transcoded") + j * BEAT / 4, bell(hz(m), 0.8), pan=0.4, gain=0.06)

# ---- 3 · Breakdown under the phone: no kick or bass, half-time clap, the arp behind a filter.
suck(bar(BREAK) - 0.4, bar(BREAK), gain=0.6)
for n in range(BREAK, FINALE):
    pad(bar(n), [m - 12 for m in chord(n)] + [chord(n)[0]], BAR + 0.3, gain=0.04, bright=1800, attack=0.4)
    add("music", bar(n), sine(hz(root(n) - 12), BAR) * env(BAR, a=0.3, d=1, s=0.8, r=0.5), gain=0.12)
    clap(bar(n, 2), 0.8)
    arp(n, bright=1200 + 800 * (n - BREAK), gain=0.04)
add("sfx", c("phoneAlert"), bell(hz(93), 0.7), pan=0.3, gain=0.1)
add("sfx", c("phoneAlert") + 0.1, bell(hz(98), 0.7), pan=0.3, gain=0.08)
whoosh(c("openCard"), 0.3, gain=0.5, pan=0.3)
click(c("tap"), 1.0, pitch=1500)
thock(c("tap"), 0.7)
whoosh(c("tap") + 0.05, c("resumed") - c("tap"), gain=0.45, pan=0.1)
ping(c("resumed"), 0.4, root=77)
for j, m in enumerate([74, 81, 86]):
    add("sfx", c("resumed") + j * BEAT / 4, bell(hz(m), 1.0), pan=-0.2, gain=0.07)
# The build: a snare roll over the back half of the last bar, into the formation.
riser(bar(FINALE - 1, 1), bar(FINALE), gain=1.2)
for k in range(8):
    snare(bar(FINALE - 1, 2) + k * BEAT / 4, 0.3 + 0.7 * k / 8)
suck(bar(FINALE) - 0.4, bar(FINALE) - 0.03, gain=0.6)

# ---- 4 · Finale: the brightest drop, on the wall and the lockup.
crash(bar(FINALE), 1.2)
boom(bar(FINALE), 1.3)
ping(c("gather"), 0.8, root=74)
for n in range(FINALE, STOP + 1):
    if n < STOP:
        groove(n, bright=1500)
        arp(n, bright=5200, gain=0.05)
        pad(bar(n), chord(n), BAR + 0.2, gain=0.03, bright=2400, attack=0.2)
    else:
        # The final ping lands inside the last bar: one hit, then the tonic rings out.
        hit = c("finalPing")
        for b in range(4):
            if bar(n, b) < hit:
                kick(bar(n, b), 1.0)
                hat(bar(n, b + 0.5), 0.8, open_=True)
        crash(hit, 0.9)
        kick(hit, 1.1)
        pad(hit, [50, 57, 62, 64, 69], DUR - hit + 0.5, gain=0.05, bright=2600, attack=0.05)  # Dm(add9)
        add("music", hit, sine(hz(26), 2.5) * expdecay(2.5, 1.0), gain=0.3)
for j, m in enumerate([74, 77, 81, 86]):
    add("sfx", c("tagline") + j * BEAT / 2, bell(hz(m), 1.2), pan=-0.2 + 0.15 * j, gain=0.06)
whoosh(c("lockup"), 0.5, gain=0.6)
ping(c("finalPing"), 0.9, root=74)
