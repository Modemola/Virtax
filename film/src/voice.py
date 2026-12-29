"""Speaks the film: build/voice.wav, 171 s long, and film.srt. Each phrase is [scene, second in it, words, what the caption says if not the same].

    KOKORO=<folder with model.onnx and voices.bin> python3 src/voice.py
"""
import json, os, re, sys
import numpy as np, soundfile
from kokoro_onnx import Kokoro

HERE = os.path.dirname(os.path.abspath(__file__)); RATE = 24000
lengths = [16, 33, 18, 14, 23, 21, 15, 11, 11, 9]


def main():
    speak = Kokoro(f"{os.environ['KOKORO']}/model.onnx", f"{os.environ['KOKORO']}/voices.bin")
    phrases, track, last, srt, bad = json.load(open(f"{HERE}/voice.json")), np.zeros(sum(lengths) * RATE, np.float32), 0, [], 0
    clock = lambda t: f"{int(t // 3600):02}:{int(t // 60 % 60):02}:{int(t % 60):02},{int(t * 1000 % 1000):03}"
    for scene, second, words in phrases:
        sound, _ = speak.create(words.replace("Virtax", "Vertax"), voice="am_michael", speed=1.0, lang="en-us")
        loud = np.flatnonzero(np.abs(sound) > 0.004); sound = sound[max(0, loud[0] - 300): loud[-1] + 1500]
        begin = sum(lengths[:scene - 1]) + second; end = begin + len(sound) / RATE; room = sum(lengths[:scene]) - end
        wrong = "  OVERLAPS" if begin < last else "  LEAVES THE SCENE" if room < 0.15 else ""; bad += bool(wrong)
        print(f"{scene:2} {second:5.1f} to {second + len(sound) / RATE:5.1f}  {words[:70]}{wrong}")
        at = round(begin * RATE); track[at: at + len(sound)] += sound; last = end
        srt.append(f"{len(srt) + 1}\n{clock(begin)} --> {clock(max(end, min(begin + 1.2, end + 0.4)))}\n{words}\n")
    soundfile.write(f"{HERE}/../build/voice.wav", track, RATE); open(f"{HERE}/../film.srt", "w").write("\n".join(srt))
    sys.exit(1 if bad else 0)


main()
