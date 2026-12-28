#!/usr/bin/env python3
"""Synthesize the Rocket League plugin's sound effects as 16-bit mono 44.1 kHz WAVs.

Pure stdlib (math/struct/wave/random) with a fixed seed, so output is deterministic.
Loops are built from integer cycles of their base frequency and are seamless.

Usage:
    python make_sounds.py [--out DIR]
"""
import argparse
import math
import os
import random
import struct
import wave
from pathlib import Path

SR = 44100
SEED = 0x524C5346  # "RLSF"

rng = random.Random(SEED)


def clamp(x, lo, hi):
    return lo if x < lo else (hi if x > hi else x)


def write_wav(path: Path, samples):
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "w") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        frames = struct.pack("<" + "h" * len(samples), *samples)
        w.writeframes(frames)


def to_int16(samples):
    out = []
    for s in samples:
        v = int(round(clamp(s, -1.0, 1.0) * 32767.0))
        if v < -32768:
            v = -32768
        if v > 32767:
            v = 32767
        out.append(v)
    return out


def fade(samples, fade_in=0.005, fade_out=0.020):
    n = len(samples)
    fi = int(fade_in * SR)
    fo = int(fade_out * SR)
    out = list(samples)
    for i in range(min(fi, n)):
        out[i] *= i / max(1, fi)
    for i in range(min(fo, n)):
        out[n - 1 - i] *= i / max(1, fo)
    return out


def sine(freq, t, phase=0.0):
    return math.sin(2.0 * math.pi * freq * t + phase)


def noise_sum(t, dur, n_harm, f0, f_lo, f_hi, decay=1.0, seed_off=0):
    # Deterministic "filtered noise" as a sum of sinusoids at harmonic spacing 1/dur,
    # so the result loops seamlessly. Each harmonic gets a random amplitude/phase.
    r = random.Random(SEED + seed_off)
    # build harmonic list once
    val = 0.0
    # harmonic index range
    k0 = max(1, int(f_lo * dur))
    k1 = int(f_hi * dur)
    for k in range(k0, k1 + 1):
        freq = k / dur
        amp = r.random() ** decay
        phase = r.random() * 2 * math.pi
        val += amp * math.sin(2 * math.pi * freq * t + phase)
    return val


def normalize(samples, peak=0.85):
    mx = max((abs(s) for s in samples), default=1.0)
    if mx < 1e-9:
        return samples
    g = peak / mx
    return [s * g for s in samples]


def synth_engine_loop(dur=1.0):
    n = int(SR * dur)
    f0 = 90.0  # fundamental (integer cycles in 1.0s)
    samples = []
    for i in range(n):
        t = i / SR
        v = 0.0
        # low fundamental + harmonics
        for h, amp in ((1, 0.55), (2, 0.25), (3, 0.12), (4, 0.06), (5, 0.03)):
            v += amp * sine(f0 * h, t)
        # slight noise via high harmonics
        v += 0.05 * noise_sum(t, dur, 0, 1200, 1200, 2600, decay=2.0, seed_off=1)
        samples.append(v)
    samples = normalize(samples, 0.7)
    return to_int16(samples)


def synth_boost_loop(dur=0.9):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        v = 0.0
        # low rumble (80 Hz -> 72 cycles in 0.9s)
        v += 0.45 * sine(80.0, t)
        v += 0.20 * sine(160.0, t)
        # filtered noise (seamless)
        v += 0.55 * noise_sum(t, dur, 0, 200, 200, 1800, decay=1.6, seed_off=2)
        samples.append(v)
    samples = normalize(samples, 0.85)
    return to_int16(samples)


def synth_jump(dur=0.14):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        # whoosh: downward sweep + thump
        f = 420.0 - 300.0 * (t / dur)
        v = 0.6 * sine(f, t) * (1.0 - t / dur) ** 0.6
        # noise burst
        r = random.Random(SEED + 3 + i)
        v += 0.25 * r.uniform(-1, 1) * (1.0 - t / dur) ** 1.2
        # thump
        v += 0.4 * sine(90.0, t) * math.exp(-t * 28.0)
        samples.append(v)
    samples = fade(samples, 0.003, 0.030)
    samples = normalize(samples, 0.9)
    return to_int16(samples)


def synth_land(dur=0.16):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        v = 0.7 * sine(58.0, t) * math.exp(-t * 18.0)
        r = random.Random(SEED + 4 + i)
        v += 0.18 * r.uniform(-1, 1) * math.exp(-t * 22.0)
        samples.append(v)
    samples = fade(samples, 0.002, 0.040)
    samples = normalize(samples, 0.85)
    return to_int16(samples)


def synth_ball_hit(dur=0.16):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        v = 0.0
        v += 0.7 * sine(220.0, t) * math.exp(-t * 26.0)
        v += 0.45 * sine(440.0, t) * math.exp(-t * 30.0)
        v += 0.3 * sine(880.0, t) * math.exp(-t * 40.0)
        r = random.Random(SEED + 5 + i)
        v += 0.12 * r.uniform(-1, 1) * math.exp(-t * 35.0)
        samples.append(v)
    samples = fade(samples, 0.001, 0.040)
    samples = normalize(samples, 0.95)
    return to_int16(samples)


def synth_wall_hit(dur=0.15):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        v = 0.65 * sine(78.0, t) * math.exp(-t * 20.0)
        r = random.Random(SEED + 6 + i)
        v += 0.22 * r.uniform(-1, 1) * math.exp(-t * 24.0)
        samples.append(v)
    samples = fade(samples, 0.002, 0.040)
    samples = normalize(samples, 0.85)
    return to_int16(samples)


def synth_pad_pickup(dur=0.22):
    n = int(SR * dur)
    samples = []
    # two-note chime
    for i in range(n):
        t = i / SR
        v = 0.0
        # first note 880 for first 0.1s
        if t < 0.10:
            v += 0.5 * sine(880.0, t) * math.exp(-(t) * 12.0)
        else:
            tt = t - 0.08
            v += 0.55 * sine(1320.0, t) * math.exp(-(t - 0.08) * 10.0)
        v += 0.2 * sine(1760.0, t) * math.exp(-t * 14.0)
        samples.append(v)
    samples = fade(samples, 0.002, 0.060)
    samples = normalize(samples, 0.8)
    return to_int16(samples)


def synth_goal(dur=0.9):
    n = int(SR * dur)
    samples = []
    # chord C major with vibrato, celebratory
    for i in range(n):
        t = i / SR
        env = (1.0 - t / dur) ** 0.7
        vib = 1.0 + 0.004 * math.sin(2 * math.pi * 5.5 * t)
        v = 0.0
        for f in (261.63, 329.63, 392.00, 523.25):
            v += (0.22 * sine(f * vib, t)) 
        v *= env
        # attack
        if t < 0.02:
            v *= t / 0.02
        samples.append(v)
    samples = fade(samples, 0.005, 0.120)
    samples = normalize(samples, 0.9)
    return to_int16(samples)


def synth_flip_reset(dur=0.25):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        f = 1200.0 + 800.0 * (t / dur)
        v = 0.5 * sine(f, t) * (1.0 - t / dur) ** 0.8
        v += 0.25 * sine(f * 1.5, t) * (1.0 - t / dur) ** 1.0
        r = random.Random(SEED + 7 + i)
        v += 0.08 * r.uniform(-1, 1) * (1.0 - t / dur) ** 1.5
        samples.append(v)
    samples = fade(samples, 0.002, 0.050)
    samples = normalize(samples, 0.8)
    return to_int16(samples)


def synth_supersonic(dur=0.35):
    n = int(SR * dur)
    samples = []
    for i in range(n):
        t = i / SR
        # boom: low sine + noise, decay
        env = math.exp(-t * 4.5)
        v = 0.6 * sine(48.0, t) * env
        v += 0.35 * sine(96.0, t) * env
        r = random.Random(SEED + 8 + i)
        v += 0.45 * r.uniform(-1, 1) * env * (0.6 + 0.4 * (1 - t / dur))
        # attack click
        if t < 0.005:
            v *= t / 0.005
        samples.append(v)
    samples = fade(samples, 0.001, 0.100)
    samples = normalize(samples, 0.95)
    return to_int16(samples)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=r"D:\streamer-clips-2\rl-assets\converted\sounds")
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    jobs = [
        ("engine_loop.wav", synth_engine_loop),
        ("boost_loop.wav", synth_boost_loop),
        ("jump.wav", synth_jump),
        ("land.wav", synth_land),
        ("ball_hit.wav", synth_ball_hit),
        ("wall_hit.wav", synth_wall_hit),
        ("pad_pickup.wav", synth_pad_pickup),
        ("goal.wav", synth_goal),
        ("flip_reset.wav", synth_flip_reset),
        ("supersonic.wav", synth_supersonic),
    ]
    total = 0
    for name, fn in jobs:
        samples = fn()
        path = out / name
        write_wav(path, samples)
        sz = path.stat().st_size
        total += sz
        print(f"  + {name} ({sz} bytes, {len(samples)} samples)")
    print(f"total: {total} bytes across {len(jobs)} files")


if __name__ == "__main__":
    main()
