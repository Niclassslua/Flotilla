"""Keys: warm lo-fi in F major. Rhodes chords, brushed swung drums, a round bass, vinyl crackle.

The scatter is a loose Rhodes that gets busier and more detuned with every window, then a tape
stop drags it down into the dot; from the mark on it's a relaxed, confident groove, and the fold
resolves on a wide Fmaj9."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "kit.py")).read(), globals())

CHORDS = {
    "Fmaj7": ([53, 57, 60, 64], 41),
    "Am7": ([52, 55, 57, 60], 45),
    "Dm7": ([50, 53, 57, 60], 38),
    "Bbmaj7": ([50, 53, 57, 58], 46),
    "C7sus": ([48, 53, 55, 58], 36),
    "Fmaj9": ([53, 57, 60, 64, 67], 41),
}
PROG = ["Fmaj7", "Am7", "Dm7", "Bbmaj7"]
LINE = [72, 74, 76, 79, 77, 76, 74, 72]  # a lazy top line, one phrase per two bars


def chord_at(n):
    if n >= LOCK:
        return "Fmaj9"
    if n == LOCK - 1:
        return "C7sus"
    return PROG[(n - MARK) % 4] if n >= MARK else "Fmaj7"


def rhodes(f, dur=1.4, wobble=0.0):
    t = t_(dur)
    drift = 1 + wobble * np.sin(2 * np.pi * 0.7 * t + f)
    idx = 1.3 * np.exp(-t / 0.35)
    s = np.sin(2 * np.pi * f * drift * t + idx * np.sin(2 * np.pi * f * drift * t))
    s += 0.12 * np.sin(2 * np.pi * f * 14 * t) * np.exp(-t / 0.02)  # the tine
    s *= 1 + 0.15 * np.sin(2 * np.pi * 4.5 * t)  # tremolo
    return np.tanh(1.2 * s) * expdecay(dur, 0.8, a=0.004)


def flute(f, dur):
    t = t_(dur)
    s = np.sin(2 * np.pi * f * t + 0.6 * np.sin(2 * np.pi * 5 * t) * 0.01 * f / 100) + 0.08 * filt(noise(dur), "band", [f * 0.8, f * 3])
    return s * env(dur, a=0.08, d=0.3, s=0.7, r=0.2)


def bass(f, dur):
    t = t_(dur)
    s = np.tanh(1.5 * (np.sin(2 * np.pi * f * t) + 0.3 * np.sin(2 * np.pi * 2 * f * t)))
    return s * env(dur, a=0.01, d=0.25, s=0.5, r=0.05)


def kick(start, gain=1.0):
    dur = 0.3
    f = 52 + 70 * np.exp(-t_(dur) / 0.02)
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.1, a=0.002), gain=0.5 * gain)
    kicks.append(start)


def brush(start, gain=1.0, dur=0.22):
    s = filt(noise(dur), "band", [900, 6000]) * env(dur, a=0.015, d=0.08, s=0.2, r=0.1)
    add("drums", start, s, pan=-0.1, gain=0.2 * gain)


def shaker(start, gain=1.0):
    add("drums", start, filt(noise(0.06), "high", 6000) * env(0.06, a=0.01, d=0.03, s=0, r=0.01), pan=0.35, gain=0.1 * gain)


def swung(n, e):
    """16th `e` of bar `n`, with a lazy 60% swing."""
    return bar(n) + e * BEAT / 4 + (0.2 * BEAT / 4 if e % 2 else 0)


ui_sounds(root=72)
score_stingers(rhodes, key=-2)

# ---- Vinyl: a quiet bed of crackle and hiss under the whole film.
hiss = filt(noise(DUR), "band", [800, 7000]) * 0.012
crackle = np.zeros(int(DUR * SR))
for i in RNG.integers(0, len(crackle) - 200, size=int(DUR * 9)):
    crackle[i:i + 60] += RNG.uniform(-1, 1) * np.exp(-np.arange(60) / 8) * RNG.uniform(0.05, 0.25)
add("pad", 0, filt(hiss + filt(crackle, "high", 1500), "low", 9000), gain=0.6)

# ---- 1 · Scatter: a loose Rhodes, busier and more out of tune with every window; then a tape stop.
for i, st in enumerate(CUE["scatterPops"]):
    notes = CHORDS["Fmaj7"][0]
    for k in range(2 + i // 5):
        add("music", st + k * 0.13, rhodes(hz(notes[(i + k) % 4] + 12 * (k % 2)), 1.2, wobble=0.002 + 0.0015 * i), pan=float(RNG.uniform(-0.7, 0.7)), gain=0.07)
for n in range(1, MARK):
    notes, root = CHORDS["Fmaj7"]
    for e in (0, 6, 10):
        st = swung(n, e)
        if bar(1, 1) <= st < one("implode"):
            add("music", st, bass(hz(root), 0.3), gain=0.18)
stop = one("implode")
d = one("silence") - stop
t = t_(d)
glide = np.cumsum(hz(65) * np.clip(1 - t / d, 0.02, 1) ** 2) / SR
add("music", stop, np.sin(2 * np.pi * glide) * np.linspace(1, 0, len(t)) * 0.8 + filt(noise(d), "low", 400) * np.linspace(0.3, 0, len(t)), gain=0.15)

# ---- 2 · Mark: a wide Rhodes chord on the ping, then a lazy arpeggio.
for m in CHORDS["Fmaj9"][0]:
    add("music", one("drop1"), rhodes(hz(m + 12), 3.0), pan=-0.4 + (m % 5) / 5, gain=0.07)
for j, m in enumerate([72, 76, 79, 81, 84, 81]):
    add("music", one("reveal") + j * BEAT / 2, rhodes(hz(m), 1.6), pan=0.2, gain=0.07)

# ---- From the launch on: Rhodes comping, round bass, brushes and shaker.
half_time = range(PHONE, END)
for n in range(LAUNCH, LOCK):
    notes, root = CHORDS[chord_at(n)]
    groove = n >= FLEET and n not in half_time
    for e in (0, 7, 10):  # comping hits, pushed off the beat
        for m in notes:
            add("music", swung(n, e), rhodes(hz(m + 12), 1.2 if e == 0 else 0.6), pan=-0.3 + (m % 4) / 5, gain=0.045 if e == 0 else 0.03)
    if n >= FLEET:
        for e, m, dur in [(0, root, 0.45), (6, root + 7, 0.3), (8, root + 12, 0.3), (11, root + 7, 0.3), (14, root + 10, 0.25)]:
            if n in half_time and e not in (0, 8):
                continue
            add("music", swung(n, e), bass(hz(m), dur), gain=0.2)
    if groove:
        for e in (0, 10):
            kick(swung(n, e))
        for e in (4, 12):
            brush(swung(n, e), 1.0)
        for e in range(16):
            shaker(swung(n, e), 0.9 if e % 2 else 0.5)
        if (n - FLEET) % 2 == 0:
            for j in range(4):
                add("music", bar(n, j), flute(hz(LINE[(j + n) % 8]), BEAT * 0.9), pan=0.3, gain=0.05)
    elif n >= FLEET:
        kick(swung(n, 0), 0.8)
        brush(swung(n, 8), 0.8, dur=0.35)
for k, st in enumerate(CUE["landings"]):
    add("music", st, rhodes(hz([65, 69, 72, 76, 77, 81][k]), 0.9), pan=-0.6 + 0.24 * k, gain=0.08)
for k in range(16):
    brush(bar(LOCK - 1, 2) + k * BEAT / 8, 0.3 + 0.7 * k / 16, dur=0.12)

# ---- 7 · The fold: a wide Fmaj9, and the top line once more, slowly.
for m in CHORDS["Fmaj9"][0] + [72, 76]:
    add("music", one("drop3"), rhodes(hz(m), 4.0), pan=-0.5 + (m % 6) / 5, gain=0.06)
for j, m in enumerate([72, 74, 76, 79, 81]):
    add("music", one("tagline") + j * BEAT / 2, flute(hz(m), BEAT * 0.9), pan=0.3, gain=0.06)
add("music", one("lockup") + 0.4, rhodes(hz(65), 3.5) + rhodes(hz(72), 3.5), gain=0.08)
