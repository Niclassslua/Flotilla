"""Shared sound design for the scores: the UI's clicks, whooshes and landings, the ping and the boom.
A score runs `exec(open(KIT).read(), globals())` and then only has to write its music."""

ACT_BAR_OF = ACT_BAR
MARK, LAUNCH, FLEET, FEATURES, PHONE, END = (ACT_BAR[k] for k in ["mark", "launch", "fleet", "features", "companion", "end"])
LOCK = END + 1
LAST_BAR = int(DUR / BAR) + 1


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
    """The film's signature: a tuned sonar pulse with a long tail and ping-pong echoes."""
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


def ui_sounds(root=74):
    """Every interface sound in the film, at the frame the picture puts it on."""
    add("sfx", 0, sweep(noise(0.45), "low", 6000, 300) * np.linspace(1, 0, int(0.45 * SR)) ** 1.5, gain=0.22)
    for i, st in enumerate(CUE["scatterPops"]):
        if i:
            whoosh(st - 0.2, 0.22, gain=0.4, up=False, pan=float(RNG.uniform(-0.6, 0.6)))
    riser(one("rain"), one("implode"))
    suck(one("implode"), one("silence"))
    ping(one("drop1"), root=root)
    boom(one("drop1"))
    whoosh(one("hull"), 0.3, gain=0.5, pan=-0.3)
    whoosh(one("toApp"), 0.9, gain=0.8, up=False)
    whoosh(one("launcherLift"), 0.7, gain=0.8)
    for k in range(48):
        st = one("typeFrom") + (one("typeTo") - one("typeFrom")) * (k + 1) / 48
        click(st, 0.26 + 0.1 * RNG.random(), pitch=float(2600 + 900 * RNG.random()))
    click(one("agentPick"), 0.5, pitch=3000)
    thock(one("launchKey"), 1.3)
    click(one("launchKey"), 0.8)
    riser(one("shutter") - 0.3, bar(FLEET), gain=1.2)
    suck(one("shutter"), bar(FLEET), gain=0.6)
    ping(one("drop2"), 0.6, root=root - 5)
    boom(one("drop2"), 1.1)
    for st in CUE["landings"]:
        thock(st, 1.0)
    whoosh(one("straighten"), 0.9, gain=0.7)
    for st in CUE["feature"]:
        whoosh(st - 0.15, 0.45, gain=0.8, pan=0.4)
    thock(one("keyPress"), 1.1)
    click(one("chipOpen"), 0.9, pitch=1800)
    click(one("chipPick"), 0.9, pitch=2600)
    whoosh(one("handoff"), 0.35, gain=0.6, pan=0.5)
    for k, st in enumerate(CUE["flights"]):
        whoosh(st, 0.3, gain=0.45, pan=-0.4 + 0.18 * k)
    for st in CUE["boardMoves"]:
        whoosh(st, 0.4, gain=0.55, pan=0.4)
    whoosh(one("phoneIn"), 0.8, gain=0.9)
    whoosh(one("openCard"), 0.3, gain=0.5, pan=0.5)
    click(one("tap"), 1.0, pitch=1500)
    thock(one("tap"), 0.6)
    whoosh(one("pullBack"), 1.3, gain=1.0, up=False)
    riser(one("wave"), one("drop3"), gain=1.1)
    suck(one("drop3") - 0.5, one("drop3"), gain=0.7)
    ping(one("drop3"), root=root)
    boom(one("drop3"), 1.2)
    whoosh(one("lockup"), 0.6, gain=0.6)
    ping(one("finalPing"), 0.75, root=root)


def stinger(start, voice, notes, gap=BEAT / 4, gain=0.12, pan=0.3, dur=1.0):
    """A little tonal answer to something on screen, in the score's own voice."""
    for k, m in enumerate(notes):
        add("sfx", start + k * gap, voice(hz(m), dur), pan=pan, gain=gain)


def score_stingers(voice, key=0):
    """The on-screen moments every score answers musically, transposed by `key` semitones."""
    stinger(one("permission"), voice, [83 + key, 79 + key], gap=BEAT / 2)
    stinger(one("approved"), voice, [76 + key, 83 + key])
    for k, st in enumerate(CUE["forks"]):
        stinger(st, voice, [[64, 67, 71, 74][k] + key], gain=0.1, pan=-0.3 + 0.2 * k)
    for k, st in enumerate(CUE["commits"]):
        stinger(st, voice, [[88, 83, 86, 81][k % 4] + key], gain=0.05, dur=0.3, pan=0.4)
    for k, st in enumerate(CUE["merges"]):
        stinger(st + 0.2, voice, [64 + key + [0, 3, 5, 7][k], 71 + key + [0, 3, 5, 7][k]], gap=0, gain=0.06)
    for k, st in enumerate(CUE["flights"]):
        stinger(st + 18 / FPS, voice, [[76, 79, 81, 83, 86, 88][k] + key], gain=0.08, dur=0.5, pan=0.5)
    stinger(one("resume"), voice, [79 + key, 83 + key, 88 + key])
    for k, st in enumerate(CUE["diffLines"]):
        stinger(st, voice, [[76, 79, 81, 83, 86, 88, 91, 93][k] + key], gain=0.04, dur=0.25, pan=0.5)
    stinger(one("merge"), voice, [64 + key, 71 + key, 76 + key, 83 + key], gain=0.11)
    stinger(one("phoneAlert"), voice, [88 + key, 95 + key], gap=0.1, gain=0.12, pan=0.5)
    stinger(one("resumed"), voice, [71 + key, 76 + key, 83 + key], gain=0.1, pan=0.5)
