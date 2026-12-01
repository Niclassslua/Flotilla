"""Hardcut: a hard trap-style product-commercial track at 130 BPM (65 half-time) in F# minor,
arranged around the picture's hits and silences.

The instruments are real recordings: Apple Loops from GarageBand/Logic's "Hip Hop" pack (the
"Honor" family: beat, sub bass, synth arp, synth lead), chosen by measuring every loop against
stems separated from the reference spot and keeping the closest. They're time-stretched from 61
to 65 BPM and moved into F# minor with Rubber Band, and the bass is a real 808: one note
sampled from the pack's "Stone Cold Sub Bass", re-pitched to follow the family's bass line,
triggered on the reference's kick pattern and sliding between notes. Apple Loops are
royalty-free inside a production but can't be redistributed as files, so they're read from this
Mac's library at render time and cached in out/loops, never committed. Needs GarageBand or Logic's
loop library and `rubberband` (brew install rubberband).

v-hardcut-synth.py is the earlier, fully synthesized version of the same arrangement."""
import subprocess

import librosa

exec(open(os.path.join(os.path.dirname(SCORE_PATH), "bed.py")).read(), globals())

TARGET_LUFS = -11  # mixed hot, like the genre
BASS_DUCK = 0.35  # the 808 rides with the kick, so it barely ducks

LOOP_LIBRARY = "/Library/Audio/Apple Loops/Apple/01 Hip Hop"
CACHE = os.path.join(os.path.dirname(os.path.abspath(out_path)), "loops")
HALF_TIME_BPM = 65.0
HALF_BEAT = 60 / HALF_TIME_BPM  # one half-time beat = two of the film's beats

# Loop families from the Hip Hop pack that were written to play together: (source BPM, semitones to
# F# minor, beat, sub bass, arp, lead). HARDCUT_FAMILY picks one; "honor" measured closest.
FAMILIES = {
    "honor": (61.0, 5, "Honor Beat", "Honor Sub Bass", "Honor Synth Arp", "Honor Synth Lead"),
    "epoch": (61.0, 5, "Epoch Beat", "Epoch Sub Bass", "Epoch Synth Arp", "Epoch Orchestra Hits"),
    "fantasy": (68.5, -1, "Fantasy Beat", "Fantasy Sub Bass", "Fantasy Synth 03", "Fantasy Synth 01"),
}
SOURCE_BPM, SEMITONES, BEAT_NAME, BASS_NAME, ARP_NAME, LEAD_NAME = FAMILIES[os.environ.get("HARDCUT_FAMILY", "honor")]


def loop(name):
    """A stereo loop from the library, stretched, transposed and resampled to the score's rate."""
    os.makedirs(CACHE, exist_ok=True)
    out = os.path.join(CACHE, f"{name} @{HALF_TIME_BPM:g} {SEMITONES:+d}.wav")
    if not os.path.exists(out):
        src = os.path.join(LOOP_LIBRARY, name + ".caf")
        tmp = os.path.join(CACHE, "_decoded.wav")
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", src, "-ar", "44100", tmp], check=True)
        semis = "0" if "Beat" in name else str(SEMITONES)
        subprocess.run(["rubberband", "-q", "--fine", "-t", f"{SOURCE_BPM / HALF_TIME_BPM:.6f}", "-p", semis, tmp, out],
                       check=True, capture_output=True)
    y, _ = librosa.load(out, sr=SR, mono=False)
    y = y if y.ndim == 2 else np.stack([y, y])
    return y.T.copy()  # (n, 2)


def norm(y, rms):
    return y / (np.sqrt(np.mean(y ** 2)) + 1e-9) * rms


# Levels in the ratio the reference's separated stems have.
BEAT_LOOP = norm(loop(BEAT_NAME), 0.17)
BASS_GUIDE = loop(BASS_NAME)  # the family's own bass line: only read for its notes (see bass_note)
ARP_LOOP = norm(loop(ARP_NAME), 0.1)
LEAD_LOOP = norm(loop(LEAD_NAME), 0.07)
LOOP_LEN = BEAT_LOOP.shape[0] / SR  # a family's loops all share one length


def one_shot_kick():
    """The loop's own kick, cut out as a sample: the strongest low-end onset in its first bar."""
    mono = BEAT_LOOP.mean(axis=1)
    low = filt(mono, "low", 150)
    ons = librosa.onset.onset_detect(y=low, sr=SR, units="samples", backtrack=True)
    strength = [np.abs(low[o:o + int(0.05 * SR)]).max() for o in ons]
    k = int(np.argmax(strength))  # the loudest low-end onset is the kick
    i = int(ons[k])
    nxt = int(ons[k + 1]) if k + 1 < len(ons) else i + int(0.4 * SR)
    hit = BEAT_LOOP[i:i + min(int(0.36 * SR), nxt - i)].copy()  # stop before the next hit
    hit *= np.linspace(1, 0, hit.shape[0])[:, None] ** 0.6
    return hit / (np.abs(hit).max() + 1e-9)


KICK = one_shot_kick()


def real_kick(start, gain=1.0):
    add("drums", start, KICK, gain=0.55 * gain)
    kicks.append(start)


# ---- The 808: one long note sampled from "Stone Cold Sub Bass" (Hip Hop pack), played like an 808
# sampler: re-pitched per note, triggered on the kick pattern, sliding into the next note.
def sample_808():
    y, _ = librosa.load(os.path.join(LOOP_LIBRARY, "Stone Cold Sub Bass.caf"), sr=SR, mono=True, offset=1.86, duration=1.86)
    body = filt(y[int(0.15 * SR):int(0.8 * SR)], "low", 150)
    X = np.abs(np.fft.rfft(body * np.hanning(len(body)), n=1 << 17))
    fr = np.fft.rfftfreq(1 << 17, 1 / SR)
    band = (fr > 25) & (fr < 120)
    f0 = fr[band][np.argmax(X[band])]
    y[-int(0.05 * SR):] *= np.linspace(1, 0, int(0.05 * SR))
    return y / (np.abs(y).max() + 1e-9), f0


S808, F0_808 = sample_808()


def note808(midi, dur, glide_to=None, glide=0.07, drive=1.6):
    """One 808 note: the sample read at the note's rate, sliding to `glide_to` over its last `glide` s."""
    n = int(dur * SR)
    rate = np.full(n, hz(midi) / F0_808)
    if glide_to is not None and glide_to != midi:
        g = min(n, int(glide * SR))
        rate[n - g:] = np.geomspace(hz(midi), hz(glide_to), g) / F0_808
    pos = np.cumsum(rate)
    pos = pos[pos < len(S808) - 1]
    s = np.interp(pos, np.arange(len(S808)), S808)
    s = np.tanh(drive * s) / np.tanh(drive)
    s[-min(len(s), int(0.012 * SR)):] *= np.linspace(1, 0, min(len(s), int(0.012 * SR)))
    return s


def bass_note(t):
    """The family bass line's note at song time t (its loop tiled from the drop), as MIDI."""
    pos = ((t - bar(3)) % LOOP_LEN) if t >= bar(3) else (t % LOOP_LEN)
    i = int(pos * SR)
    seg = filt(BASS_GUIDE[i:i + int(0.25 * SR)].mean(axis=1), "low", 150)
    if len(seg) < 2048 or np.abs(seg).max() < 1e-4:
        return 30  # F#1
    X = np.abs(np.fft.rfft(seg * np.hanning(len(seg)), n=1 << 15))
    fr = np.fft.rfftfreq(1 << 15, 1 / SR)
    band = (fr > 28) & (fr < 110)
    return int(round(librosa.hz_to_midi(fr[band][np.argmax(X[band])])))


def bassline(start, end, triggers, gain=1.0, breaths=True):
    """808 notes on `triggers` within [start, end): each holds to the next and slides into it;
    with `breaths`, silent for the last beat of every two-bar phrase."""
    ts = sorted(t for t in triggers if start <= t < end)
    if not ts or ts[0] > start + 0.01:
        ts = [start] + ts
    for k, t0 in enumerate(ts):
        t1 = ts[k + 1] if k + 1 < len(ts) else end
        if breaths:
            phrase_bar = int(t0 / BAR) + 1
            gap = bar(phrase_bar + (1 if phrase_bar % 2 else 0), 3)  # last beat of this two-bar phrase
            if t0 >= gap:
                continue
            t1 = min(t1, gap)
        midi = bass_note(t0 + 0.02)
        nxt = bass_note(t1 + 0.02) if k + 1 < len(ts) and t1 == ts[k + 1] else None
        add("bass", t0, note808(midi, t1 - t0, glide_to=nxt), gain=0.62 * gain)


def place(bus, y, start, end, gain=1.0, offset=0.0, fade=0.004, filt_spec=None):
    """Tile loop `y` over [start, end) seconds, its downbeats on bar lines, starting `offset` into it."""
    n = int((end - start) * SR)
    if n <= 0:
        return
    i0 = int((offset % LOOP_LEN) * SR)
    reps = int(np.ceil((n + i0) / y.shape[0])) + 1
    seg = np.tile(y, (reps, 1))[i0:i0 + n].copy()
    if filt_spec:
        seg = np.stack([filt(seg[:, c], *filt_spec) for c in range(2)], axis=1)
    f = max(1, int(fade * SR))
    seg[:f] *= np.linspace(0, 1, f)[:, None]
    seg[-f:] *= np.linspace(1, 0, f)[:, None]
    add(bus, start, seg, gain=gain)


DROP, BREAK, BUILD, FINALE = cue_bar("drop"), 13, 15, cue_bar("finale")
HIT = c("finalHit")


def impact(start, length=0.42):
    """A cold-open hit: the band's first kick, all instruments at once, then nothing (the stops gate
    the rest). The loop's first kick lands one half-time beat in, so the slice starts there."""
    for bus, y, g in (("drums", BEAT_LOOP, 1.0), ("music", ARP_LOOP, 0.9)):
        place(bus, y, start, start + length, gain=g, offset=HALF_BEAT, fade=0.002)
    add("bass", start, note808(30, length), gain=0.7)
    boom(start, 0.7)


mix["bass"] = np.zeros((N, 2))  # its own bus, so the phrase breaths can cut it alone

# ---- 1 · Cold open: hit, silence, hit, silence, hit; then the arp and hats into the dead stop.
for st in CUE["openHits"]:
    impact(st)
place("music", ARP_LOOP, bar(2, 1), bar(DROP), gain=0.8, filt_spec=("low", 1800))
place("drums", BEAT_LOOP, bar(2, 1), bar(DROP), gain=0.7, filt_spec=("high", 5000))
riser(bar(2, 1), bar(DROP), gain=0.6)

# ---- 2 · Drop and groove: the band, the bass breathing on the last beat of every phrase.
boom(bar(DROP), 1.2)
place("drums", BEAT_LOOP, bar(DROP), bar(BREAK), filt_spec=("low", 9000))
bassline(bar(DROP), bar(BREAK), CUE["kicks"])
place("music", ARP_LOOP, bar(DROP), bar(BREAK), filt_spec=("low", 6500))
# The loop's own kick, played on the reference's syncopated pattern (the picture uses the same grid).
for st in CUE["kicks"]:
    if bar(DROP) <= st < bar(BREAK):
        real_kick(st, 0.7)

# Picture hits inside the groove, kept under the band.
for st in CUE["scenes"][1:7]:
    whoosh(st - 0.28, 0.28, gain=0.5, up=True, pan=0.2)
click(c("keycapIn"), 0.7, pitch=2600)
thock(c("keyPress"), 1.3)
for j, m in enumerate([90, 90]):
    add("sfx", c("permissionAlert") + j * BEAT / 4, bell(hz(m), 0.5, index=3), pan=0.3, gain=0.06)
whoosh(c("flip") - 0.1, 0.35, gain=0.7, up=False, pan=-0.2)
click(c("flip"), 0.9, pitch=1600)
for j, m in enumerate([85, 90, 97]):
    add("sfx", c("zeroTokens") + j * BEAT / 4, bell(hz(m), 0.8), pan=0.4, gain=0.045)

# ---- 3 · Breakdown under the phone: no kick; the bass softer, the arp filtered, the hats still ticking.
suck(bar(BREAK) - 0.35, bar(BREAK), gain=0.5)
place("music", ARP_LOOP, bar(BREAK), bar(BUILD), gain=0.9, filt_spec=("low", 1400))
bassline(bar(BREAK), bar(BUILD), [bar(n) for n in range(BREAK, BUILD)], gain=0.6, breaths=False)
place("drums", BEAT_LOOP, bar(BREAK), bar(BUILD), gain=0.8, filt_spec=("high", 5500))
add("sfx", c("phoneAlert"), bell(hz(97), 0.7), pan=0.5, gain=0.08)
add("sfx", c("phoneAlert") + 0.1, bell(hz(102), 0.7), pan=0.5, gain=0.06)
click(c("tap"), 1.0, pitch=1500)
thock(c("tap"), 0.7)

# ---- 4 · Build: the beat back without its low end, the arp in full; the dead stop follows.
place("drums", BEAT_LOOP, bar(BUILD), bar(FINALE), gain=0.9, filt_spec=("high", 180))
for k in range(8):  # the kick on every eighth, rising into the stop
    real_kick(bar(BUILD) + k * BEAT / 2, 0.5 + 0.06 * k)
place("music", ARP_LOOP, bar(BUILD), bar(FINALE), gain=1.0)
riser(bar(BUILD), bar(FINALE), gain=1.0)

# ---- 5 · Finale: the whole band plus the lead on top, then one last hit that rings out.
boom(bar(FINALE), 1.4)
ping(bar(FINALE), 0.6, root=78)
place("drums", BEAT_LOOP, bar(FINALE), HIT, filt_spec=("low", 9500))
bassline(bar(FINALE), HIT, CUE["kicks"], breaths=False)
place("music", ARP_LOOP, bar(FINALE), HIT, filt_spec=("low", 7000))
for st in CUE["kicks"]:
    if bar(FINALE) <= st < HIT:
        real_kick(st, 1.1)
place("music", LEAD_LOOP, bar(FINALE), HIT)
impact(HIT, length=0.5)
# The last note: the 808 held, sliding down as it fades out over the lockup.
tail = note808(30, DUR - HIT, glide_to=18, glide=min(1.4, (DUR - HIT) * 0.6))
tail *= np.linspace(1, 0, len(tail)) ** 0.7
add("bass", HIT, tail, gain=0.7)
ping(HIT, 0.8, root=78)
