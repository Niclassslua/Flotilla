"""Terminal film: clicky electro in A minor. Every typed character clicks; launches bleep; the
chaos rides a growing bass pulse; `clear` drops to silence; the ping answers `$ flotilla`, and a
groove arrives with the tiles."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())


def typed(start, n, cps, gain=0.3):
    for k in range(n):
        click(start + k / cps / FPS, gain * (0.8 + 0.4 * RNG.random()), pitch=float(2400 + 1200 * RNG.random()))


def bleep(start, midi, gain=0.08):
    add("sfx", start, bell(hz(midi), 0.25, index=1.2, ratio=2.0, tau=0.05), pan=float(RNG.uniform(-0.6, 0.6)), gain=gain)


STABS = [[57, 60, 64, 67], [53, 57, 60, 64], [50, 53, 57, 60], [52, 55, 59, 62]]  # Am7 F Dm7 Em7

# 1 · The shell.
typed(c("claude"), 8, 0.25)
thock(c("claudeEnter"))
for k, st in enumerate(CUE["more"]):
    bleep(st, [81, 84, 88, 86, 91, 93, 96][k])
    thock(st, 0.6)
chaos_to = c("clearEnter")
for i in range(int((chaos_to - c("claudeEnter")) / (BEAT / 2))):
    st = c("claudeEnter") + i * BEAT / 2
    prog = (st - c("claudeEnter")) / (chaos_to - c("claudeEnter"))
    bass(st, 45 if i % 4 else 57, 0.2, gain=0.12 + 0.2 * prog, bright=300 + 2500 * prog)
    hat(st + BEAT / 4, 0.3 + 0.6 * prog)
boom(c("chaos"), 0.8)
add("sfx", c("chaos"), filt(noise(0.35), "band", [600, 5000]) * expdecay(0.35, 0.06), gain=0.3)
for k in range(4):
    add("sfx", c("waiting") + k * BEAT / 2, bell(hz(88), 0.3, index=1, ratio=2, tau=0.06), pan=0.3, gain=0.1)
typed(c("clear"), 7, 0.3)
riser(c("waiting"), c("clearEnter"), 0.8)
suck(c("clearEnter"), c("clearEnter") + 0.25)

# 2 · `$ flotilla`.
typed(c("flotilla"), 10, 0.22, gain=0.35)
ping(c("flotillaEnter"), root=69)
boom(c("flotillaEnter"))
pad(c("flotillaEnter"), [57, 64, 67, 71, 72], c("tilesIn") - c("flotillaEnter") + 1, gain=0.04)
typed(c("comment"), 43, 0.9, gain=0.12)
whoosh(c("assemble"), 0.8, 0.8, up=False)

# 3–4 · The app and its features: a groove.
g0, g1 = cue_bar("tilesIn"), cue_bar("outro")
for k in range(6):
    thock(c("tilesIn") + k * 6 / FPS, 0.8)
for n in range(g0, g1):
    ch = STABS[(n - g0) % 4]
    for beat in range(4):
        kick(bar(n, beat))
        hat(bar(n, beat + 0.5), 1.0, open_=True)
        if beat in (1, 3):
            clap(bar(n, beat), 0.8)
    for e in range(8):
        bass(bar(n, e / 2), ch[0] - 12 + (12 if e % 4 == 3 else 0), BEAT / 2 * 0.8, gain=0.24, bright=1100)
    for e in (1, 4, 6, 9, 12, 14):
        for m in ch:
            add("ping", bar(n) + e * BEAT / 4, filt(saw(hz(m), 0.15), "low", 1800) * env(0.15, a=0.003, d=0.06, s=0.2, r=0.03), pan=-0.2, gain=0.018)
    pad(bar(n), ch, BAR + 0.3, gain=0.03)
for k, st in enumerate(CUE["features"]):
    whoosh(st - 0.1, 0.45, 0.8, pan=0.3)
    typed(st + 4 / FPS, 28, 0.9, gain=0.1)
    add("sfx", st + 0.3, bell(hz([76, 79, 83, 88][k]), 1.0), pan=0.3, gain=0.1)

# 5 · Outro: typed tagline, the cursor becomes the period.
suck(c("outro") - 0.4, c("outro"))
typed(c("tagline"), 25, 25 / 60, gain=0.3)
pad(c("tagline"), [57, 64, 67, 71], DUR - c("tagline"), gain=0.035)
ping(c("lockup"), root=69)
boom(c("lockup"), 0.9)
ping(c("finalPing"), 0.7, root=69)
