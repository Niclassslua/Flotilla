#!/usr/bin/env python3
"""Synthesizes the Flotilla launch film's score and sound design from oscillators and noise.

Reads the cue sheet `film cues` exports from Timeline.swift, so every ping, pop, click and chime
lands on the frame the picture puts it on. 120 BPM, mastered to −14 LUFS.

    python scripts/soundtrack.py out/cues.json out/soundtrack.wav [score]

`score` names an arrangement in scripts/scores/ (phase, sonar, tide, signal, keys); default phase.
"""
import json
import os
import sys

import numpy as np
import pyloudnorm
import soundfile
from scipy import signal

SR = 48000
RNG = np.random.default_rng(7)

cues_path, out_path = sys.argv[1], sys.argv[2]
SCORE = sys.argv[3] if len(sys.argv) > 3 else "phase"
SCORE_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "scores", SCORE + ".py")
sheet = json.load(open(cues_path))
FPS = sheet["fps"]
DUR = sheet["total"] / FPS
CUE = {k: [f / FPS for f in v] for k, v in sheet["cues"].items()}
BEAT = 60 / sheet["bpm"]
BAR = 4 * BEAT
# Each act's first bar (1-based), from the picture's timeline.
ACT_BAR = {name: int(round(r[0] / (FPS * BAR))) + 1 for name, r in sheet["acts"].items()}


def one(name):
    return CUE[name][0]


def bar(n, beat=0.0):
    return ((n - 1) * 4 + beat) * BEAT


def hz(midi):
    return 440.0 * 2 ** ((midi - 69) / 12)


N = int(DUR * SR)
mix = {name: np.zeros((N, 2)) for name in ["music", "pad", "drums", "sfx", "ping"]}


def add(bus, start, sig, pan=0.0, gain=1.0):
    """Mixes a mono or stereo signal into a bus at `start` seconds, equal-power panned."""
    i = int(round(start * SR))
    if i >= N or i + len(sig) <= 0:
        return
    if sig.ndim == 1:
        a = (pan + 1) * np.pi / 4
        sig = np.stack([sig * np.cos(a), sig * np.sin(a)], axis=1) * np.sqrt(2)
    lo = max(0, -i)
    hi = min(len(sig), N - i)
    mix[bus][i + lo:i + hi] += gain * sig[lo:hi]


def t_(dur):
    return np.arange(int(dur * SR)) / SR


def env(dur, a=0.005, d=0.1, s=0.0, r=0.05, hold=None):
    """ADSR; `hold` is how long the gate stays open before release (defaults to fill `dur`)."""
    n = int(dur * SR)
    t = np.arange(n) / SR
    hold = dur - r if hold is None else hold
    e = np.where(t < a, t / max(a, 1e-6), s + (1 - s) * np.exp(-(t - a) / max(d, 1e-6)))
    rel = np.clip((t - hold) / max(r, 1e-6), 0, 1)
    return e * (1 - rel)


def expdecay(dur, tau, a=0.002):
    t = t_(dur)
    return np.minimum(t / a, 1) * np.exp(-t / tau)


def sine(f, dur, phase=0.0):
    return np.sin(2 * np.pi * f * t_(dur) + phase)


def saw(f, dur):
    """PolyBLEP sawtooth; `f` may be a scalar or a per-sample array."""
    n = int(dur * SR)
    f = np.broadcast_to(np.asarray(f, float), (n,))
    dt = f / SR
    ph = np.cumsum(dt) % 1.0
    y = 2 * ph - 1
    m = ph < dt
    x = ph[m] / dt[m]
    y[m] -= x + x - x * x - 1
    m = ph > 1 - dt
    x = (ph[m] - 1) / dt[m]
    y[m] -= x * x + x + x + 1
    return y


def layer(*sigs):
    """Sums signals of different lengths, all starting together."""
    out = np.zeros(max(len(x) for x in sigs))
    for x in sigs:
        out[: len(x)] += x
    return out


def noise(dur):
    return RNG.standard_normal(int(dur * SR))


def filt(x, kind, freq, order=2):
    sos = signal.butter(order, freq, btype=kind, fs=SR, output="sos")
    return signal.sosfilt(sos, x)


def sweep(x, kind, f0, f1, order=2, block=256):
    """Filter whose cutoff glides exponentially from f0 to f1 across the signal."""
    out = np.zeros_like(x)
    zi = None
    nb = max(1, len(x) // block)
    for b in range(nb + 1):
        seg = x[b * block:(b + 1) * block]
        if len(seg) == 0:
            break
        fc = f0 * (f1 / f0) ** (b / nb)
        sos = signal.butter(order, min(fc, SR * 0.45), btype=kind, fs=SR, output="sos")
        if zi is None:
            zi = np.zeros((sos.shape[0], 2))
        out[b * block:b * block + len(seg)], zi = signal.sosfilt(sos, seg, zi=zi)
    return out


def fm_bell(f, dur, ratio=3.5, index=4.0, tau=1.2):
    t = t_(dur)
    idx = index * np.exp(-t / (tau * 0.35))
    return np.sin(2 * np.pi * f * t + idx * np.sin(2 * np.pi * f * ratio * t)) * expdecay(dur, tau)


def pluck(f, dur=0.35, bright=4000, tau=0.18):
    s = saw(f, dur) * 0.6 + sine(f, dur) * 0.4
    s = sweep(s, "low", bright, 300)
    return s * expdecay(dur, tau, a=0.001)


def reverb_ir(seconds=2.6, tone=5000):
    n = int(seconds * SR)
    t = np.arange(n) / SR
    ir = RNG.standard_normal((n, 2)) * np.exp(-t / (seconds / 6.9))[:, None]
    ir = np.stack([filt(ir[:, c], "low", tone) for c in range(2)], axis=1)
    ir[: int(0.012 * SR)] = 0
    return ir / np.sqrt((ir ** 2).sum(axis=0))


IR = reverb_ir()


def reverb(x, wet):
    out = np.stack([signal.fftconvolve(x[:, c], IR[:, c])[: len(x)] for c in range(2)], axis=1)
    return x + wet * out


def delay(x, time, feedback, taps=5):
    out = x.copy()
    d = int(time * SR)
    for k in range(1, taps + 1):
        g = feedback ** k
        shifted = np.zeros_like(x)
        shifted[d * k:] = x[: len(x) - d * k]
        if k % 2:
            shifted = shifted[:, ::-1]  # ping-pong
        out += g * shifted
    return out


# ---------------------------------------------------------------------------------------------
# The arrangement lives in scripts/scores/<name>.py; it runs here with this module's helpers and
# fills the buses above. `kicks` collects kick times for the sidechain.
kicks = []
exec(compile(open(SCORE_PATH).read(), SCORE_PATH, "exec"), globals())

# ---------------------------------------------------------------------------------------------
# Sidechain the music and pad to the kick.
duck = np.ones(N)
t = np.arange(N) / SR
for k in kicks:
    i = int(k * SR)
    seg = t[i:i + int(0.35 * SR)] - k
    duck[i:i + len(seg)] = np.minimum(duck[i:i + len(seg)], 1 - 0.55 * np.exp(-seg / 0.09))
mix["music"] *= duck[:, None]
mix["pad"] *= duck[:, None] ** 1.5
if "bass" in mix:  # a score's own bass bus ducks hardest, so the kick punches through it
    mix["bass"] *= duck[:, None] ** globals().get("BASS_DUCK", 1.6)

buses = {
    "music": reverb(mix["music"], 0.18),
    "pad": reverb(mix["pad"], 0.45),
    "drums": reverb(mix["drums"], 0.06),
    "sfx": reverb(mix["sfx"], 0.3),
    "ping": reverb(delay(mix["ping"], 3 * BEAT / 4, 0.38), 0.7),
}
# Any bus a score added itself (e.g. a dry bass bus) goes in as is.
for name, bus in mix.items():
    if name not in buses:
        buses[name] = bus
master = sum(buses.values())

# Silence between the implosion and the first drop, then a gentle fade at the very end.
gate = np.ones(N)
if "silence" in CUE and "drop1" in CUE:
    a, b = int(one("silence") * SR), int(one("drop1") * SR)
    gate[a:b] = 0.0
    gate[a - 480:a] = np.linspace(1, 0, 480)
# Hard stops: dead silence over each [start, end) pair in the "stops" cue, after the reverb, so no
# tail leaks into the gap. A 5 ms ramp either side keeps the cut from clicking.
if "stops" in CUE:
    st = CUE["stops"]
    ramp_n = int(0.005 * SR)
    for a, b in zip(st[0::2], st[1::2]):
        i, j = int(a * SR), int(b * SR)
        gate[i:j] = 0.0
        gate[max(0, i - ramp_n):i] *= np.linspace(1, 0, min(ramp_n, i))
        gate[j:j + ramp_n] *= np.linspace(0, 1, len(gate[j:j + ramp_n]))
fade = int(1.5 * SR)
gate[-fade:] *= np.linspace(1, 0, fade) ** 2
master *= gate[:, None]

master = np.stack([filt(master[:, c], "high", 28) for c in range(2)], axis=1)
meter = pyloudnorm.Meter(SR)
master *= 10 ** ((globals().get("TARGET_LUFS", -14) - meter.integrated_loudness(master)) / 20)
# Soft-clip anything over a −1.2 dBFS ceiling rather than letting it hit 0.
ceiling = 10 ** (-1.2 / 20)
if np.abs(master).max() > ceiling:
    master = ceiling * np.tanh(master / ceiling)
soundfile.write(out_path, master.astype(np.float32), SR, subtype="PCM_24")
print(f"wrote {out_path} ({SCORE}): {DUR:.2f}s, {meter.integrated_loudness(master):.1f} LUFS, peak {20 * np.log10(np.abs(master).max()):.1f} dBFS")
