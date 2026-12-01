"""Signal: minimal techno in A minor. A resonant acid line, dub chord stabs, a four-on-the-floor.

The scatter is the acid line alone, its filter prying open as the windows pile up; the mark is a
dub chord into a long echo; the kick arrives with the fleet; the phone is a breakdown; the fold
is the last big drop before the lockup rings out."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "kit.py")).read(), globals())

STABS = {"Am7": [57, 60, 64, 67], "Fmaj7": [53, 57, 60, 64], "Dm7": [50, 53, 57, 60], "E7sus": [52, 57, 59, 62], "Am9": [57, 60, 64, 67, 71]}
PROG = ["Am7", "Am7", "Fmaj7", "Dm7"]
ACID = [(45, 1, 0), (45, 0, 0), (57, 1, 1), (45, 0, 0), (48, 0, 0), (45, 1, 0), (55, 0, 1), (45, 0, 0),
        (52, 1, 0), (45, 0, 0), (57, 0, 1), (60, 1, 0), (45, 0, 0), (43, 0, 0), (45, 1, 0), (52, 0, 1)]  # note, accent, slide


def stab_at(n):
    if n >= LOCK:
        return "Am9"
    if n == LOCK - 1:
        return "E7sus"
    return PROG[(n - MARK) % 4] if n >= MARK else "Am7"


def resonant_lowpass(x, cutoff, q):
    """A state-variable filter with resonance; `cutoff` may vary per sample."""
    cutoff = np.broadcast_to(np.asarray(cutoff, float), x.shape)
    f = 2 * np.sin(np.pi * np.minimum(cutoff, SR / 6) / SR)
    low = band = 0.0
    out = np.empty_like(x)
    damp = 1 / q
    for i in range(len(x)):
        low += f[i] * band
        high = x[i] - low - damp * band
        band += f[i] * high
        out[i] = low
    return out


def acid(f0, f1, dur, openness, accent):
    t = t_(dur)
    glide = f0 + (f1 - f0) * np.clip(t / 0.06, 0, 1)
    env_c = np.exp(-t / (0.09 + 0.08 * accent))
    cutoff = 180 + (400 + 2600 * openness) * env_c * (1.6 if accent else 1)
    s = resonant_lowpass(saw(glide, dur), cutoff, 6 + 6 * openness)
    return np.tanh(1.8 * s) * env(dur, a=0.002, d=0.1, s=0.7, r=0.02)


def acid_bar(n, openness, gain=0.2, transpose=0):
    step = BEAT / 4
    for i, (m, acc, slide) in enumerate(ACID):
        nxt = ACID[(i + 1) % 16][0] if slide else m
        dur = step * (1.0 if slide else 0.75)
        add("music", bar(n) + i * step, acid(hz(m + transpose), hz(nxt + transpose), dur, openness, acc), pan=0.1, gain=gain * (1.2 if acc else 1))


def stab(start, name, gain=1.0, dur=0.22):
    s = sum(sum(saw(hz(m) * (1 + d), dur) for d in (-0.005, 0.005)) for m in STABS[name]) / 8
    s = filt(s, "low", 1800) * env(dur, a=0.004, d=0.1, s=0.3, r=0.05)
    add("ping", start, s, pan=-0.2, gain=0.09 * gain)  # the ping bus carries the dub delay


def blip(f, dur=0.3):
    t = t_(dur)
    return np.sin(2 * np.pi * f * t + 2 * np.exp(-t / 0.02) * np.sin(2 * np.pi * f * 3 * t)) * expdecay(dur, 0.08)


def kick(start, gain=1.0):
    dur = 0.5
    f = 44 + 120 * np.exp(-t_(dur) / 0.03)
    s = np.tanh(1.4 * np.sin(2 * np.pi * np.cumsum(f) / SR)) * expdecay(dur, 0.2, a=0.001)
    add("drums", start, s, gain=0.6 * gain)
    kicks.append(start)


def hat(start, gain=1.0, open_=False):
    dur = 0.24 if open_ else 0.05
    add("drums", start, filt(noise(dur), "high", 8000) * expdecay(dur, 0.07 if open_ else 0.012), pan=0.25, gain=0.12 * gain)


def clap(start, gain=1.0):
    s = np.zeros(int(0.3 * SR))
    for k, off in enumerate([0, 0.012, 0.024]):
        burst = filt(noise(0.25), "band", [900, 2600]) * expdecay(0.25, 0.07 if k == 2 else 0.008)
        i = int(off * SR)
        s[i:i + len(burst)] += burst[: len(s) - i]
    add("drums", start, s, pan=-0.1, gain=0.22 * gain)


ui_sounds(root=69)
score_stingers(blip, key=5)

# ---- 1 · Scatter: the acid line alone, prying open as windows pile in.
for n in range(1, MARK):
    if bar(n) >= one("implode"):
        break
    acid_bar(n, openness=min(1, (n - 1) / 2.4 + 0.1), gain=0.14 + 0.05 * (n - 1))
for i, st in enumerate(CUE["scatterPops"]):
    add("sfx", st, blip(hz([81, 84, 88, 91, 93][i % 5] + 12 * (i > 9)), 0.2), pan=float(RNG.uniform(-0.8, 0.8)), gain=0.06)
stab(one("chaos"), "Am7", 1.6, dur=0.4)

# ---- 2 · Mark: one dub chord into a long echo; soft stabs on the offbeat.
stab(one("drop1"), "Am9", 2.0, dur=1.2)
for n in range(MARK, LAUNCH):
    for beat in range(4):
        stab(bar(n, beat + 0.5), stab_at(n), 0.5)

# ---- 3 · Launch: offbeat hats and a filtered acid line, no kick yet.
for n in range(LAUNCH, FLEET):
    for beat in range(4):
        hat(bar(n, beat + 0.5), 0.8, open_=True)
        stab(bar(n, beat + 0.5), stab_at(n), 0.45)
    acid_bar(n, openness=0.25, gain=0.12)

# ---- 4 onward · Four on the floor; the acid line opens and closes per feature; a breakdown for the
# phone; a snare-roll into the fold.
for k, st in enumerate(CUE["landings"]):
    add("sfx", st, blip(hz([69, 72, 76, 79, 81, 84][k]), 0.4), pan=-0.6 + 0.24 * k, gain=0.1)
half_time = range(PHONE, END)
for n in range(FLEET, LOCK):
    breakdown = n in half_time
    if not breakdown:
        for beat in range(4):
            kick(bar(n, beat))
            hat(bar(n, beat + 0.5), 1.0, open_=True)
            if beat in (1, 3):
                clap(bar(n, beat))
        for e in range(16):
            if e % 2:
                hat(bar(n) + e * BEAT / 4, 0.35)
        openness = 0.35 + 0.55 * abs(np.sin((n - FLEET) / 3.2))
        acid_bar(n, openness=openness, gain=0.15)
    else:
        add("pad", bar(n), sum(filt(saw(hz(m) * 1.003, BAR) + saw(hz(m), BAR), "low", 1200) for m in STABS[stab_at(n)]) / 8 * env(BAR, a=0.4, d=1, s=0.8, r=0.3), gain=0.25)
    for beat in range(4):
        stab(bar(n, beat + 0.5), stab_at(n), 0.6 if not breakdown else 0.9)
for k in range(16):
    clap(bar(LOCK - 1, 2) + k * BEAT / 8, 0.3 + 0.7 * k / 16)

# ---- 7 · The fold: the Am9 dub chord, the acid line one last time, and a long tail.
stab(one("drop3"), "Am9", 2.4, dur=2.0)
for n in range(LOCK, LOCK + 1):
    for beat in range(4):
        kick(bar(n, beat), 0.8)
    acid_bar(n, openness=0.9, gain=0.14)
add("pad", one("drop3"), sum(filt(saw(hz(m) * 1.003, DUR - one("drop3")) + saw(hz(m), DUR - one("drop3")), "low", 1600) for m in STABS["Am9"]) / 10 * env(DUR - one("drop3"), a=0.3, d=1.5, s=0.7, r=1.5), gain=0.25)
