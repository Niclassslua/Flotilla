"""Instruments and effects for the variant films' scores. No assumptions about cue names:
a score runs `exec(open(BED).read(), globals())`, then places everything itself."""


def c(name, i=0):
    """Cue time in seconds."""
    return CUE[name][i]


def click(start, gain=1.0, pitch=2400):
    s = filt(noise(0.012), "band", [pitch * 0.6, pitch * 1.6]) * expdecay(0.012, 0.002)
    s = layer(s, np.zeros(int(0.03 * SR)), 0.3 * sine(pitch, 0.02) * expdecay(0.02, 0.004))
    add("sfx", start, s, gain=0.4 * gain)


def thock(start, gain=1.0, bus="sfx"):
    s = layer(sine(170, 0.08) * expdecay(0.08, 0.02), filt(noise(0.02), "band", [1500, 4000]) * expdecay(0.02, 0.003) * 0.5)
    add(bus, start, s, gain=0.45 * gain)


def whoosh(start, dur=0.4, gain=1.0, up=True, pan=0.0):
    n = noise(dur)
    s = sweep(n, "low", 400, 7000) if up else sweep(n, "low", 7000, 400)
    s = filt(s, "high", 250) * np.sin(np.linspace(0, np.pi, len(s))) ** 2
    add("sfx", start, s, pan=pan, gain=0.2 * gain)


def riser(start, end, gain=1.0):
    d = end - start
    add("sfx", start, filt(sweep(noise(d), "low", 300, 9000), "high", 200) * np.linspace(0, 1, int(d * SR)) ** 2.5, gain=0.16 * gain)


def suck(start, end, gain=1.0):
    d = end - start
    add("sfx", start, sweep(noise(d), "low", 8000, 200) * np.linspace(1, 0, int(d * SR)) ** 0.5, gain=0.22 * gain)


def ping(start, gain=1.0, root=74):
    dur = 3.2
    t = t_(dur)
    f = hz(root) * (1 - 0.006 * (1 - np.exp(-t / 0.4)))
    body = np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.9, a=0.003)
    body += 0.25 * np.sin(2 * np.pi * hz(root - 12) * t) * expdecay(dur, 1.4)
    body += 0.08 * np.sin(2 * np.pi * hz(root) * 2.76 * t) * expdecay(dur, 0.2)
    add("ping", start, body, gain=0.34 * gain)


def boom(start, gain=1.0):
    dur = 1.8
    f = np.geomspace(80, 30, int(dur * SR))
    add("drums", start, np.sin(2 * np.pi * np.cumsum(f) / SR) * expdecay(dur, 0.5), gain=0.55 * gain)


def kick(start, gain=1.0, tone=46):
    dur = 0.45
    f = tone + 110 * np.exp(-t_(dur) / 0.03)
    add("drums", start, np.tanh(1.3 * np.sin(2 * np.pi * np.cumsum(f) / SR)) * expdecay(dur, 0.17, a=0.001), gain=0.6 * gain)
    kicks.append(start)


def hat(start, gain=1.0, open_=False, pan=0.25):
    dur = 0.22 if open_ else 0.05
    add("drums", start, filt(noise(dur), "high", 7500) * expdecay(dur, 0.065 if open_ else 0.012), pan=pan, gain=0.12 * gain)


def clap(start, gain=1.0):
    s = np.zeros(int(0.3 * SR))
    for k, off in enumerate([0, 0.012, 0.024]):
        burst = filt(noise(0.25), "band", [900, 2600]) * expdecay(0.25, 0.07 if k == 2 else 0.008)
        i = int(off * SR)
        s[i:i + len(burst)] += burst[: len(s) - i]
    add("drums", start, s, pan=-0.1, gain=0.22 * gain)


def bell(f, dur=1.2, index=2.0, ratio=3.5, tau=0.5):
    return fm_bell(f, dur, ratio=ratio, index=index, tau=tau)


def pad(start, notes, dur, gain=0.045, bright=1600, attack=0.5):
    for k, m in enumerate(notes):
        for det, pan in [(-0.07, -0.6), (0.07, 0.6)]:
            s = filt(saw(hz(m + det), dur), "low", bright) * env(dur, a=attack, d=1.0, s=0.8, r=min(1.0, dur / 3))
            add("pad", start, s, pan=pan * (0.3 + 0.2 * k / max(1, len(notes))), gain=gain)


def bass(start, midi, dur, gain=0.28, bright=900):
    s = filt(saw(hz(midi), dur) * 0.7 + sine(hz(midi), dur) * 0.6, "low", bright)
    add("music", start, s * env(dur, a=0.004, d=0.12, s=0.5, r=0.03), gain=gain)


def drone(start, midi, dur, gain=0.12, bright=220):
    s = filt(saw(hz(midi), dur) + saw(hz(midi) * 1.003, dur), "low", bright)
    add("music", start, s * env(dur, a=min(1.5, dur / 3), d=1, s=1, r=min(1.5, dur / 3)), gain=gain)


def bars(section):
    """(first bar, one past last bar) of a named section, 1-based."""
    a, b = sheet["acts"][section]
    return int(round(a / FPS / BAR)) + 1, int(round(b / FPS / BAR)) + 1


def cue_bar(name, i=0):
    return int(c(name, i) / BAR) + 1
