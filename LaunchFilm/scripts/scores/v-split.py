"""Split: stereo contrast. The left ear is "without": detuned clusters, an anxious clock, error
buzzes. The right ear is "with": calm major chords and chimes. At the takeover the left falls away
and the right opens into the whole stereo field."""
exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())

TAKE = c("takeover")


def left(start, sig, gain):
    add("music", start, sig, pan=-0.95, gain=gain)


def right(start, sig, gain, bus="music"):
    add(bus, start, sig, pan=0.95, gain=gain)


def buzz(start, dur=0.35):
    s = np.tanh(3 * (saw(hz(38), dur) + saw(hz(38.6), dur))) * env(dur, a=0.005, d=0.1, s=0.6, r=0.05)
    left(start, filt(s, "low", 1400), 0.12)


# Left: a clock that runs a little fast, and clusters that won't resolve.
for k in range(int(TAKE / (BEAT / 2 * 0.97))):
    st = k * BEAT / 2 * 0.97
    left(st, filt(noise(0.03), "band", [2500, 6000]) * expdecay(0.03, 0.006), 0.35 if k % 2 else 0.22)
for n in range(1, cue_bar("takeover") + 1):
    cluster = [50, 51, 56, 57] if n % 2 else [49, 50, 55, 56]
    for m in cluster:
        left(bar(n), filt(saw(hz(m) * 1.004, BAR) + saw(hz(m), BAR), "low", 900) * env(BAR, a=0.3, d=1, s=0.7, r=0.3), 0.02)
# Right: calm chords, a gentle pluck.
CHORDS = [[53, 60, 64, 69], [50, 57, 60, 65], [55, 62, 65, 70], [48, 55, 60, 64]]  # F, Dm, Gm7, C
for n in range(1, cue_bar("takeover") + 1):
    ch = CHORDS[(n - 1) % 4]
    for m in ch:
        right(bar(n), filt(saw(hz(m) * 1.003, BAR + 0.3) + saw(hz(m), BAR + 0.3), "low", 1500) * env(BAR + 0.3, a=0.5, d=1, s=0.8, r=0.5), 0.022, bus="pad")
    for e in (0, 3, 6, 10, 12):
        right(bar(n) + e * BEAT / 4, pluck(hz(ch[e % 4] + 12), 0.4, bright=3500, tau=0.15), 0.06)

# The four moments, each side answering in its own way.
for k, st in enumerate(CUE["events"]):
    whoosh(st - 0.1, 0.4, 0.6, pan=0)
    buzz(st + 0.2)
    buzz(st + 0.6)
    right(st + 0.4, bell(hz([81, 84, 88, 91][k]), 1.2), 0.1, bus="sfx")
thock(c("keyPress"), 1.0)
right(c("approved"), bell(hz(84), 1.2), 0.1, bus="sfx")
for k in range(10):
    buzz(c("conflict") + k * 0.12, 0.08)

# The takeover: everything to the right, then the whole field.
suck(TAKE - 0.8, TAKE, 0.8)
boom(TAKE, 1.1)
ping(TAKE, 0.6, root=77)
for n in range(cue_bar("takeover"), cue_bar("lockup")):
    ch = CHORDS[(n - 1) % 4]
    pad(bar(n), ch, BAR + 0.3, gain=0.045, bright=2000)
    for beat in range(4):
        kick(bar(n, beat), 0.8)
        hat(bar(n, beat + 0.5), 0.8, open_=True)
    for e in range(16):
        add("music", bar(n) + e * BEAT / 4, pluck(hz(ch[e % 4] + 12 + (12 if e % 8 >= 4 else 0)), 0.3, bright=4500, tau=0.1), pan=0.4 if e % 2 else -0.4, gain=0.06)
ping(c("lockup"), root=77)
boom(c("lockup"))
pad(c("lockup"), [53, 60, 64, 67, 72], DUR - c("lockup"), gain=0.05, bright=1800)
ping(c("finalPing"), 0.7, root=77)
