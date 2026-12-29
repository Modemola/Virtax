"""Writes build/terms.json: what each terminal of the film shows at each of its frames, out of demo/recordings alone.

It reads them with the code of demo/video.py. No line of a terminal is written anywhere in film/.
"""
import json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__)); sys.dont_write_bytecode = True
sys.path.insert(0, f"{HERE}/../../demo")
import video

FPS = 60


def shot(term):
    """The screen as runs of the same look: [column, row, text, colour, bold, guessed]."""
    grey, runs = term.grey(), []
    for y in range(term.screen.lines):
        row = term.screen.buffer[y]
        for x in sorted(row):
            one = row[x]; look = [one.fg, bool(one.bold), (y, x) in grey]
            if not one.data.strip(): continue
            if runs and runs[-1][1] == y and runs[-1][3:] == look and x - runs[-1][0] - len(runs[-1][2]) in (0, 1):
                runs[-1][2] += " " * (x - runs[-1][0] - len(runs[-1][2])) + one.data
            else: runs.append([x, y, one.data, *look])
    return {"runs": runs, "cursor": [term.screen.cursor.x, term.screen.cursor.y]}


def film(term, length, second):
    """[from frame, screen] wherever the screen changes; second(t) is the second of the recording at second t of the scene."""
    out = []
    for frame in range(round(length * FPS)):
        term.to(second(frame / FPS)); now = shot(term)
        if not out or out[-1][1] != now: out.append([frame, now])
    return out


def side(name, columns, lines):
    return video.Term([f for f in video.load("agent.json") if f[1] == name], columns, lines)


def cut(parts):
    """As agent() in demo/video.py: between two cuts the film goes in step with the recording."""
    def second(t):
        since, start = [part for part in parts if part[0] <= t][-1]
        return min([start + t - since] + [part[1] - 0.01 for part in parts if part[0] > t][:1])
    return second


def main():
    out = {}
    # 1: the request alone, and then the same screen once its result is there.
    person = video.load("agent.json"); asked = next(t for t, who, text in person if who == "person" and "clean.sh" in text)
    result = next(t for t, who, text in person if who == "person" and "removes 5138 files" in text)
    out["hook"] = film(side("person", 98, 16), 16, lambda t: asked if t < 6.6 else result + 0.3)
    # 2: cut like demo/video.py, in step with the voice. Only waiting is left out.
    parts = [(0, 50.4), (10.4, 166.5), (19.0, 197.0), (19.8, 205.4), (22.9, 235.2), (23.6, 240.1), (26.5, 263.9)]
    for name in ("agent", "person"): out[name] = film(side(name, 98, 16), 33, cut(parts))
    # 4: one command, typed over its guess.
    typed = video.Term(video.load("already.cast"), 92, 10); typed.guesses = True
    enter = [t for t, _, text in video.load("already.cast") if "133;C;8" in text][0]
    out["typing"] = film(typed, 14, lambda t: enter - 8.8 + t)
    # 5: as wide as it was recorded (narrower, a long guess would overwrite itself); the film cuts it off at the window's edge.
    # Both, 2.5 times as fast, with the waiting counted as demo/record.py measured it.
    out["waits"] = {}
    for name in ("plain", "already"):
        term = video.Term(video.load(f"{name}.cast"), 100, 18); term.guesses = name == "already"
        out[f"twice_{name}"] = film(term, 23, lambda t: 11 + t * 2.5); out["waits"][name] = video.waits(f"{name}.cast")
    # 6: an order comes in while the guess stands there.
    frames = video.load("changed.json"); marks = {text: t for t, what, text in frames if what == "m"}
    term = video.Term(frames, 92, 10); term.guesses = True
    out["changed"] = film(term, 21, lambda t: marks["order"] - 5.5 + t); out["marks"] = marks
    json.dump(out, open(f"{HERE}/../build/terms.json", "w"), ensure_ascii=False, separators=(",", ":"))
    return out


if __name__ == "__main__":
    out = main()
    for name, at in ("hook", 0), ("hook", -1), ("twice_plain", -1), ("twice_already", -1), ("typing", 0), ("changed", 0), ("changed", -1):
        frame, screen = out[name][at]; print(f"--- {name} from frame {frame}, {len(out[name])} screens")
        rows = {}
        for x, y, text, colour, bold, guess in screen["runs"]: rows[y] = rows.get(y, "").ljust(x) + text
        for y in sorted(rows): print(f"{y:3} {rows[y]}")
