"""Armada: nautical. A low drone and a sea swell; a soft ping for every radar contact; a two-tone
distress beacon; ship's bells as courses dock; wooden knocks for the cargo; a march into formation."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())

# The sea: drone and swell under everything.
drone(0, 26, DUR, gain=0.1, bright=160)
drone(0, 33, DUR, gain=0.06, bright=200)
t = t_(DUR)
swell = filt(noise(DUR), "low", 700) * (0.5 + 0.5 * np.sin(2 * np.pi * t / 5.5) ** 2)
add("pad", 0, swell, gain=0.05)

# 1 · Contacts.
for k, st in enumerate(CUE["reveals"]):
    ping(st, 0.35, root=[81, 86, 83, 88, 79, 84][k % 6])
for k in range(8):  # the beacon: two tones, alternating
    st = c("beacon") + k * BEAT / 2
    add("sfx", st, bell(hz(88 if k % 2 == 0 else 84), 0.35, index=0.8, ratio=2.0, tau=0.1), pan=0.2, gain=0.1)
ping(c("ping"), 1.0, root=74)
boom(c("ping"), 0.8)
whoosh(c("card"), 0.3, 0.5, pan=0.3)
thock(c("keyPress"), 1.1)
add("sfx", c("approved"), bell(hz(81), 1.2), pan=0.2, gain=0.1)
add("sfx", c("approved") + BEAT / 4, bell(hz(86), 1.2), pan=0.2, gain=0.1)
pad(c("ping"), [50, 57, 62, 65], c("courses") - c("ping") + 0.5, gain=0.035, bright=1100)


def tom(start, gain=1.0, midi=40):
    f = hz(midi) * (1 + 0.5 * np.exp(-t_(0.5) / 0.04))
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(0.5, 0.16), gain=0.45 * gain)
    kicks.append(start)


def ships_bell(start, gain=1.0):
    add("sfx", start, bell(hz(79), 2.5, index=3.0, ratio=2.41, tau=1.0), pan=0.2, gain=0.12 * gain)


# 2 · Courses: a rowing rhythm; a ship's bell for each dock.
for n in range(bars("courses")[0], bars("handoff")[0]):
    for beat in range(4):
        tom(bar(n, beat), 1.0 if beat % 2 == 0 else 0.6, midi=38 if beat % 2 == 0 else 45)
    pad(bar(n), [[50, 57, 62, 65], [46, 53, 58, 62], [48, 55, 60, 64]][(n) % 3], BAR + 0.3, gain=0.035, bright=1300)
for st in CUE["docks"]:
    ships_bell(st)

# 3 · Handoff: rope and cargo.
whoosh(c("handoff"), 1.0, 0.6)
for st in CUE["cargo"]:
    add("sfx", st, filt(noise(0.06), "band", [300, 1200]) * expdecay(0.06, 0.02) + 0, pan=-0.3, gain=0.3)
    add("sfx", st + 24 / FPS, filt(noise(0.06), "band", [300, 1200]) * expdecay(0.06, 0.02), pan=0.3, gain=0.3)
    add("sfx", st + 24 / FPS, bell(hz(86), 0.3, index=0.8, tau=0.08), pan=0.4, gain=0.06)
pad(c("handoff"), [53, 57, 60, 65], c("formation") - c("handoff"), gain=0.035, bright=1300)

# 4 · Formation: a march in D major, brass swelling, into the mark.
for n in range(bars("formation")[0], bars("end")[0] + 1):
    for beat in range(4):
        kick(bar(n, beat), 0.8)
        for s16 in range(4):
            if s16 == 0 or (s16 == 2 and beat % 2 == 1):
                clap(bar(n, beat) + s16 * BEAT / 4, 0.45 if s16 else 0.7)
    ch = [[50, 57, 62, 66], [55, 62, 67, 71], [57, 64, 69, 73]][n % 3]
    for m in ch:
        s = sum(saw(hz(m) * (1 + d), BAR) for d in (-0.003, 0, 0.003)) / 3
        add("music", bar(n), sweep(s, "low", 400, 2600) * env(BAR, a=0.3, d=0.8, s=0.7, r=0.3), gain=0.035)
riser(c("converge") - 1.5, c("lockup"))
suck(c("lockup") - 0.4, c("lockup"))
ping(c("lockup"), root=74)
boom(c("lockup"), 1.2)
pad(c("lockup"), [50, 57, 62, 66, 69, 76], DUR - c("lockup"), gain=0.05, bright=1800)
ships_bell(c("lockup") + 0.6, 0.8)
ping(c("finalPing"), 0.75, root=74)
