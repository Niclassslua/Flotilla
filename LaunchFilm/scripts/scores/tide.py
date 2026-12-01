"""Tide: cinematic. Strings, piano, timpani and brass in C minor, lifting to C major at the lockup.

Single piano notes fall in with the windows and tremolo strings swell under them; the mark
lands on timpani and a brass chord; the fleet rides a staccato string ostinato; the fold opens
onto C major with the choir."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "kit.py")).read(), globals())

CHORDS = {
    "Cm": [48, 55, 60, 63, 67],
    "Ab": [44, 51, 56, 60, 63],
    "Eb": [51, 55, 58, 63, 67],
    "Bb": [46, 53, 58, 62, 65],
    "G": [43, 50, 55, 59, 62],
    "C": [48, 55, 60, 64, 67, 74],
}
PROG = ["Cm", "Ab", "Eb", "Bb"]
MELODY = [79, 75, 74, 72, 70, 72, 74, 67]  # G Eb D C Bb C D G — one note per bar through the fleet


def chord_at(n):
    if n >= LOCK:
        return "C"
    if n == LOCK - 1:
        return "G"
    return PROG[(n - MARK) % 4] if n >= MARK else "Cm"


def strings(f, dur, attack=0.3, bright=2400, vib=True):
    t = t_(dur)
    wob = 1 + (0.003 * np.sin(2 * np.pi * 5.2 * t) * np.clip(t / 0.6, 0, 1) if vib else 0)
    s = sum(saw(f * wob * (1 + d), dur) for d in (-0.009, -0.004, 0, 0.004, 0.009)) / 5
    return filt(s, "low", bright) * env(dur, a=attack, d=0.6, s=0.85, r=min(0.4, dur / 3))


def staccato(f, dur=0.2):
    s = sum(saw(f * (1 + d), dur) for d in (-0.006, 0, 0.006)) / 3
    return filt(s, "low", 2600) * env(dur, a=0.008, d=0.07, s=0.2, r=0.04)


def piano(f, dur=1.6):
    t = t_(dur)
    idx = 1.8 * np.exp(-t / 0.18)
    s = np.sin(2 * np.pi * f * t + idx * np.sin(2 * np.pi * f * 1.0 * t))
    s += 0.25 * np.sin(2 * np.pi * f * 2.001 * t) * np.exp(-t / 0.4)
    return s * expdecay(dur, 0.7, a=0.002)


def brass(f, dur):
    s = sum(saw(f * (1 + d), dur) for d in (-0.003, 0, 0.003)) / 3
    return sweep(s, "low", 350, 3200) * env(dur, a=0.25, d=0.8, s=0.7, r=0.4)


def choir(f, dur):
    t = t_(dur)
    s = sum(np.sin(2 * np.pi * f * (1 + d) * t + 0.4 * np.sin(2 * np.pi * 5 * t)) for d in (-0.004, 0, 0.004)) / 3
    s = filt(s + 0.3 * saw(f, dur), "band", [450, 1500])
    return s * env(dur, a=0.6, d=1.0, s=0.8, r=0.8)


def timpani(start, midi=36, gain=1.0):
    dur = 1.6
    t = t_(dur)
    f = hz(midi) * (1 + 0.08 * np.exp(-t / 0.05))
    s = layer(np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.55), filt(noise(0.08), "low", 900) * expdecay(0.08, 0.02) * 0.6)
    add("drums", start, s, gain=0.5 * gain)
    kicks.append(start)


ui_sounds(root=72)
score_stingers(piano, key=-4)

# ---- 1 · Scatter: a piano note falls with each window; tremolo strings swell under the pile.
for i, st in enumerate(CUE["scatterPops"]):
    m = [72, 75, 79, 74, 70, 77, 67, 79, 82, 75, 84, 72, 79, 86, 75, 87][i]
    add("music", st, piano(hz(m), 1.4), pan=float(RNG.uniform(-0.7, 0.7)), gain=0.1)
trem_from, trem_to = one("rain"), one("implode")
for k in range(int((trem_to - trem_from) / (BEAT / 4))):
    st = trem_from + k * BEAT / 4
    level = (k / ((trem_to - trem_from) / (BEAT / 4))) ** 1.6
    for m in (48, 55, 60, 63):
        add("music", st, staccato(hz(m), 0.14), pan=-0.3 + 0.2 * (m % 4), gain=0.03 + 0.07 * level)
timpani(one("chaos"), 36, 1.2)
add("music", one("chaos"), brass(hz(48), 0.9) + brass(hz(55), 0.9) + brass(hz(60), 0.9), gain=0.07)
for k in range(3):
    add("sfx", one("waiting") + k * BEAT / 2, piano(hz(87), 0.8), pan=0.3, gain=0.12)

# ---- 2 · Mark: timpani, a brass swell on C minor, then the piano states the theme.
timpani(one("drop1"), 36, 1.4)
for m in (36, 48, 55, 60, 63):
    add("music", one("drop1"), brass(hz(m), 3.2), pan=0, gain=0.05)
for j, m in enumerate([72, 79, 75, 74, 72, 67]):
    add("music", one("reveal") + j * BEAT / 2, piano(hz(m), 1.8), pan=-0.2, gain=0.12)

# ---- Long strings under everything from the mark on.
for n in range(MARK, LOCK + 1):
    notes = CHORDS[chord_at(n)]
    dur = BAR + 0.5 if n < LOCK else DUR - bar(LOCK) + 0.5
    for k, m in enumerate(notes):
        add("pad", bar(n) - 0.05, strings(hz(m), dur, attack=0.5), pan=-0.5 + k / len(notes), gain=0.045)

# ---- 3 · Launch: piano eighths over the chord, quiet and expectant.
for n in range(LAUNCH, FLEET):
    notes = CHORDS[chord_at(n)]
    for e in range(8):
        add("music", bar(n, e / 2), piano(hz(notes[[2, 3, 4, 3][e % 4]] + 12), 0.8), pan=0.2, gain=0.07)

# ---- 4 onward · The fleet: staccato ostinato, timpani on 1 and 3, brass on the downbeat,
# the melody on top; half-time for the phone; a timpani roll into the fold.
for k, st in enumerate(CUE["landings"]):
    add("music", st, staccato(hz([60, 63, 67, 72, 75, 79][k]), 0.25), pan=-0.6 + 0.24 * k, gain=0.12)
half_time = range(PHONE, END)
for n in range(FLEET, LOCK):
    notes = CHORDS[chord_at(n)]
    sparse = n in half_time
    for e in range(16):
        if sparse and e % 4:
            continue
        m = notes[[0, 2, 1, 2][e % 4]] + (12 if e % 8 >= 4 else 0)
        add("music", bar(n) + e * BEAT / 4, staccato(hz(m)), pan=-0.35 if e % 2 else 0.35, gain=0.075)
    for beat in (0, 2):
        timpani(bar(n, beat), notes[0] - 12, 0.8 if not sparse else 0.6)
    if not sparse:
        add("music", bar(n), brass(hz(notes[0]), 1.6) + brass(hz(notes[2]), 1.6), gain=0.035)
        add("music", bar(n), strings(hz(MELODY[(n - FLEET) % 8] + 12), BAR, attack=0.15, bright=3600), pan=0.1, gain=0.06)
    else:
        add("music", bar(n), choir(hz(notes[2] + 12), BAR), gain=0.08)
for k in range(24):
    timpani(bar(LOCK - 1, 1) + k * BEAT / 8, 43, 0.25 + 0.7 * k / 24)

# ---- 7 · The fold opens onto C major.
for m in (48, 55, 60, 64, 67, 72, 76):
    add("music", one("drop3"), strings(hz(m), DUR - one("drop3"), attack=0.08, bright=4200), pan=-0.6 + (m % 7) / 5, gain=0.04)
    add("music", one("drop3"), choir(hz(m + 12), DUR - one("drop3")), gain=0.03)
timpani(one("drop3"), 36, 1.5)
for j, m in enumerate([72, 76, 79, 84, 86]):
    add("music", one("tagline") + j * BEAT / 2, piano(hz(m), 2.2), pan=0.2, gain=0.12)
add("music", one("lockup") + 0.4, piano(hz(60), 3.0) + piano(hz(67), 3.0), gain=0.1)
