"""The film's music and its few sounds, worked out here from sines and noise: build/music.wav (48 kHz, stereo, 171 s)."""
import os
import numpy as np, soundfile

R, LONG = 48000, 171; HERE = os.path.dirname(os.path.abspath(__file__)); dice = np.random.default_rng(2026)
out = np.zeros((LONG * R, 2)); starts = np.cumsum([0, 16, 33, 18, 14, 23, 21, 15, 11, 11])
note = lambda n: 440 * 2 ** ((n - 69) / 12)


def smooth(x, hertz):  # a soft low-pass, by way of the spectrum
    f = np.fft.rfftfreq(len(x), 1 / R); return np.fft.irfft(np.fft.rfft(x) / (1 + (f / hertz) ** 4), len(x))


def put(at, sound, loud, pan=0.0):
    a = round(at * R); sound = sound[: max(0, len(out) - a)]
    out[a: a + len(sound), 0] += sound * loud * np.cos((pan + 1) * np.pi / 4); out[a: a + len(sound), 1] += sound * loud * np.sin((pan + 1) * np.pi / 4)


def pad(notes, long):
    t = np.arange(round(long * R)) / R; env = np.clip(t / 2.2, 0, 1) ** 1.5 * np.clip((long - t) / 2.6, 0, 1) ** 1.5; both = []
    for side in (-1, 1):
        x = sum(sum(np.sin(2 * np.pi * note(n) * k * (1 + side * 0.0011) * t + dice.uniform(0, 6.28)) / k ** 2.1 for k in (1, 2, 3, 4)) for n in notes)
        both.append(x * env * (1 + 0.12 * np.sin(2 * np.pi * 0.17 * t + side)))
    return both


def pluck(n, long=1.6):
    t = np.arange(round(long * R)) / R; return (np.sin(2 * np.pi * note(n) * t) + 0.35 * np.sin(4 * np.pi * note(n) * t) * np.exp(-6 * t)) * np.exp(-3.6 * t) * np.clip(t / 0.006, 0, 1)


def air(long, low, high, peak=0.5):  # a breath of noise that opens and closes
    t = np.linspace(0, 1, round(long * R)); x = dice.standard_normal(len(t)); dark, light = smooth(x, low), smooth(x, high)
    shape = np.where(t < peak, t / peak, (1 - t) / (1 - peak)) ** 2; return (dark + (light - dark) * shape) * shape


def chime(*notes):
    t = np.arange(2 * R) / R; return sum(np.where(t > n * 0.07, np.sin(2 * np.pi * note(k) * (t - n * 0.07)) * np.exp(-3.2 * np.maximum(0, t - n * 0.07)), 0) for n, k in enumerate(notes))


# Four calm chords of eight seconds each: D minor 9, B flat major 7, F, C. The ending rests on F.
chords = [(38, 57, 60, 64, 65), (34, 57, 58, 62, 65), (41, 57, 60, 64, 69), (36, 55, 60, 62, 67)]
for n, at in enumerate(range(0, LONG, 8)):
    chord = chords[2] if at >= 160 else chords[n % 4]; left, right = pad(chord[1:], min(10.4, LONG - at)); bass = pad((chord[0],), min(10.4, LONG - at))[0]; a = at * R
    size = min(len(left), len(out) - a); out[a: a + size, 0] += left[:size] * 0.016 + bass[:size] * 0.045; out[a: a + size, 1] += right[:size] * 0.016 + bass[:size] * 0.045
    if 16 <= at < 160:  # a quiet pulse once the story runs
        for k, step in enumerate(np.arange(0, 8, 0.5)):
            if at + step < 162: put(at + step, pluck(chord[1 + (k * 3) % 4] + 12), 0.016 if k % 4 else 0.024, 0.5 * np.sin(k * 1.7))

hook, agent, how, typing, twice, changed, inside, killed, figures, end = starts
put(hook + 2.3, air(1.7, 300, 1900), 0.16, 0.2)                                   # the copy lifts out
rumble = smooth(dice.standard_normal(round(4.2 * R)), 190); t = np.linspace(0, 1, len(rumble)); put(hook + 7.1, rumble * np.sin(np.pi * t ** 0.7) ** 1.5, 0.75, 0.3)
for _ in range(260):                                                               # and its blocks break away, from left to right
    x = dice.beta(2, 2); click = np.exp(-np.arange(round(0.03 * R)) / R * dice.uniform(150, 400)) * np.sin(2 * np.pi * dice.uniform(900, 3400) * np.arange(round(0.03 * R)) / R); put(hook + 7.3 + x * 3.3, click, dice.uniform(0.006, 0.022), x * 0.9)
put(how + 2.5, air(1.6, 250, 1400), 0.10); put(how + 4.9, air(1.7, 300, 1900), 0.16, 0.2)
put(how + 11.0, chime(72, 77), 0.045, 0.4); put(how + 14.3, air(1.6, 300, 1700), 0.14, 0.3); put(how + 15.5, chime(65, 72, 77, 81), 0.05, 0.2)
put(changed + 5.4, chime(81), 0.05); put(changed + 6.0, air(1.9, 400, 2600, 0.25), 0.11, 0.4)
for n in range(3): put(inside + 0.5 + n * 1.5, air(1.4, 300, 1700), 0.09, -0.3 + n * 0.35)
for n in range(9):
    t = np.arange(round(0.16 * R)) / R; put(killed + 1.2 + n * 0.62, np.sin(2 * np.pi * (150 * t + 40 * np.exp(-30 * t))) * np.exp(-26 * t), 0.13, 0.4)
put(killed + 6.8, chime(72, 77), 0.045); put(end + 0.3, chime(65, 72, 77, 81, 84), 0.055)
# A small hall: a few late, soft echoes.
wet = sum(np.roll(out[:, ::-1] if n % 2 else out, round(d * R), axis=0) * g for n, (d, g) in enumerate([(0.083, 0.16), (0.127, 0.13), (0.211, 0.10), (0.337, 0.07)])); wet[: round(0.34 * R)] = 0
out += np.stack([smooth(wet[:, k], 2600) for k in (0, 1)], 1); t = np.arange(len(out)) / R; out *= (np.clip(t / 0.4, 0, 1) * np.clip((LONG - t) / 2.2, 0, 1))[:, None]
print("peak", np.abs(out).max()); soundfile.write(f"{HERE}/../build/music.wav", out / max(1, np.abs(out).max() * 1.05), R, subtype="PCM_24")
