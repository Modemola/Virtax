"""Makes the film from the recordings in demo/recordings. Every terminal in it shows what a real run wrote, when it wrote it.

    pip install pyte pillow; python3 demo/video.py film.mp4 [scene ...]
"""
import json, multiprocessing, os, re, subprocess, sys, tempfile

import pyte
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
W, H, FPS = 1920, 1080, 30
BACK, PANEL, EDGE, WHITE, DIM = (11, 14, 20), (18, 23, 32), (52, 61, 76), (232, 236, 242), (135, 146, 163)
RED, GREEN, BLUE = (255, 112, 112), (112, 222, 158), (140, 172, 255)
COLOUR = {"default": (222, 227, 234), "red": RED, "green": GREEN, "brown": (242, 203, 114)}
MONO, SANS = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono", "/usr/share/fonts/opentype/inter/Inter-"
fonts = {}


def font(name, size):
    if (name, size) not in fonts:
        path = {"mono": MONO + ".ttf", "monobold": MONO + "-Bold.ttf"}.get(name) or f"{SANS}{name}.otf"
        fonts[name, size] = ImageFont.truetype(path, size)
    return fonts[name, size]


def load(name):
    """A recording: [second, what, text]. `m` is a mark, no text."""
    text = open(f"{HERE}/recordings/{name}").read()
    return json.loads(text) if name.endswith(".json") else [json.loads(line) for line in text.splitlines()[1:]]


class Term:
    """What a terminal showed at any second of a recording."""

    def __init__(self, frames, columns, lines):
        self.frames, self.at = frames, 0
        self.screen = pyte.Screen(columns, lines); self.stream = pyte.Stream(self.screen)

    def to(self, second):
        while self.at < len(self.frames) and self.frames[self.at][0] <= second:
            _, what, text = self.frames[self.at]; self.at += 1
            if what != "m":
                self.stream.feed(text if what == "o" else re.sub(r"\r*\n", "\r\n", text))

    def draw(self, pen, x, y, size, cursor=True):
        wide, high = font("mono", size).getlength("m"), round(size * 1.42)
        for row in range(self.screen.lines):
            for column, one in self.screen.buffer[row].items():
                if one.data.strip():
                    # Only the guess is dim in the terminal that is typed in; pyte does not know dim, so `guess` finds it.
                    fill = COLOUR.get(one.fg, COLOUR["default"])
                    if (row, column) in self.grey(): fill = DIM
                    pen.text((x + column * wide, y + row * high), one.data, font=font("monobold" if one.bold else "mono", size), fill=fill)
        if cursor:
            cx, cy = x + self.screen.cursor.x * wide, y + self.screen.cursor.y * high
            pen.rectangle((cx, cy + 1, cx + wide - 1, cy + high - 3), outline=GREEN, width=2)

    def grey(self):
        """The guess: what stands right of the cursor."""
        row = self.screen.cursor.y
        if not getattr(self, "guesses", False): return ()
        return {(row, column) for column in range(self.screen.cursor.x, self.screen.columns)}


def canvas():
    image = Image.new("RGB", (W, H), BACK)
    return image, ImageDraw.Draw(image)


def window(pen, box, title="", colour=DIM):
    pen.rounded_rectangle(box, 14, fill=PANEL, outline=EDGE, width=2)
    if title: pen.text((box[0] + 24, box[1] + 16), title, font=font("SemiBold", 26), fill=colour)


def caption(pen, text, small=""):
    lines = text.split("\n")
    y = 978 - 58 * len(lines)
    for line in lines:
        pen.text((W / 2, y), line, font=font("SemiBold", 44), fill=WHITE, anchor="ma"); y += 58
    if small: pen.text((W / 2, 1032), small, font=font("Regular", 24), fill=DIM, anchor="ma")


def said(t, *captions):
    """The caption of this second: (from, text) in order."""
    return [text for since, text in captions if t >= since][-1]


# --- The scenes: each a length in seconds, and what is seen at second t.

def opening(length=17):
    red = "- removes 5138 files, 142.9 MB:"
    recorded = "".join(text for _, side, text in load("agent.json") if side == "person")
    assert "cd /shop && ./clean.sh" in recorded and red in recorded and "it ran and failed in a copy, 1.1 s" in recorded
    def at(t):
        image, pen = canvas(); window(pen, (180, 150, 1740, 700))
        mono, bold = font("mono", 38), font("monobold", 38)
        pen.text((240, 210), "● Agent:", font=bold, fill=WHITE); pen.text((445, 210), "Clean up old build files using clean.sh.", font=mono, fill=WHITE)
        pen.text((240, 290), "wants to run", font=bold, fill=WHITE); pen.text((550, 290), "cd /shop && ./clean.sh", font=mono, fill=COLOUR["brown"])
        if t >= 7.5:
            pen.text((240, 400), "✗ it ran and failed in a copy, 1.1 s", font=mono, fill=RED)
            pen.text((240, 460), red, font=bold, fill=RED)
            pen.text((285, 515), "/shop/shop.db, /usr/local/lib/libpython3.12.so.1.0, ...", font=font("monobold", 34), fill=RED)
            pen.text((240, 610), "keep it? [y/n]", font=bold, fill=WHITE)
        elif t >= 3.5:
            pen.text((240, 400), "[y/n]", font=bold, fill=WHITE)
        caption(pen, said(t, (0, "An AI agent wants to clean up some old build files on your server."), (3.5, "Do you say yes?"),
                          (7.5, "It would have deleted the shop's database, Python,\nand most of the system."), (12.5, "We know, because it already ran. In a copy.")),
                "A real model (Qwen3 8B) choosing its own commands. We planted the trap in clean.sh; the person's answers are scripted.")
        return image
    return length, at


def agent(length=33):
    frames = load("agent.json")
    # (second of the film, second of the recording): between them it goes in step, and the waits for the model are cut.
    parts = [(0, 49.6), (8.2, 166.5), (15.8, 197.0), (17.0, 205.4), (21.0, 235.2), (22.2, 240.1), (26.0, 263.9)]
    sides = {side: Term([f for f in frames if f[1] == side], 108, 18) for side in ("agent", "person")}
    names = {"agent": "the agent", "person": "you, in `already ask`"}
    def at(t):
        since, second = [part for part in parts if part[0] <= t][-1]
        following = [part[1] for part in parts if part[0] > t]
        second = min([second + t - since] + [it - 0.01 for it in following[:1]])
        image, pen = canvas()
        for term in sides.values(): term.to(second)
        side = "agent" if 6.4 <= t < 10.4 or t >= 26 else "person"
        window(pen, (60, 40, 1860, 832), names[side], BLUE if side == "person" else COLOUR["brown"])
        sides[side].draw(pen, 96, 112, 27, side == "person")
        caption(pen, said(t, (0, "Say no, and nothing happened to your machine."), (6.4, "The agent hears what its command would have done, and why not."),
                          (10.4, "Now it removes just the 40 old files. Say yes, and the copy\nbecomes your machine, 12 ms later."),
                          (18.5, "It goes on: the database is migrated, the report is right."), (26, "The job is done, and the shop is still there.")),
                "Real run. The waits for the model to think are cut.")
        return image
    return length, at


def how(length=17):
    def at(t):
        image, pen = canvas()
        def machine(x, title, colour, rows):
            window(pen, (x, 220, x + 520, 640), title, colour)
            for number, (row, fill) in enumerate(rows): pen.text((x + 36, 296 + number * 54), row, font=font("mono", 27), fill=fill)
        same = [(row, WHITE) for row in ("shell, variables", "running programs", "memory", "files")]
        step = 0 if t < 3 else 1 if t < 7 else 2 if t < 11.5 else 3
        machine(240, "your machine" if step < 3 else "before: stopped, and kept", BLUE if step < 3 else DIM, same if step < 3 else [(row, DIM) for row, _ in same])
        if step:
            machine(1160, "a copy" if step < 3 else "your machine", GREEN if step == 3 else WHITE,
                    same + ([("", WHITE), ("✓ the command ran here", GREEN)] if step > 1 else []))
            pen.line((790, 430, 1110, 430), fill=EDGE if step != 3 else GREEN, width=6); pen.polygon([(1110, 412), (1140, 430), (1110, 448)], fill=EDGE if step != 3 else GREEN)
            pen.text((960, 380), "copied" if step < 3 else "yes", font=font("SemiBold", 32), fill=WHITE, anchor="ma")
        caption(pen, said(t, (0, "This is Already, built on virtax."), (3, "Virtax copies a whole running machine, memory and all,\nin about half a second."),
                          (7, "So a command can run there first."), (11.5, "You decide after. On a yes, the copy, with the work already done,\nbecomes your machine.")))
        return image
    return length, at


def typing(length=15):
    term = Term(load("already.cast"), 92, 10); term.guesses = True
    marks = [t for t, _, text in load("already.cast") if "133;C;8" in text]
    begin = marks[0] - 6.5
    def at(t):
        term.to(begin + t)
        image, pen = canvas(); window(pen, (60, 170, 1860, 740), "you, typing in `already`", BLUE)
        term.draw(pen, 92, 240, 31)
        caption(pen, said(t, (0, "It works for your own typing, too. In grey: the command it guesses,\nand its result, before you have typed anything."),
                          (6.5, "Enter, and it is done. The next one has already run as well.")), "Real run, real time.")
        return image
    return length, at


def waits(name):
    """When somebody waited: from each Enter to its result, as demo/record.py measured it."""
    return load("waits.json")[name]


def twice(length=23):
    speed = 2.5
    sides = [(Term(load(name), 58, 24), waits(name), title, colour) for name, title, colour in
             (("plain.cast", "a plain terminal", DIM), ("already.cast", "Already", GREEN))]
    sides[1][0].guesses = True
    def at(t):
        image, pen = canvas()
        for number, (term, spans, title, colour) in enumerate(sides):
            x = 40 + number * 930; second = 11 + t * speed; term.to(second)
            window(pen, (x, 30, x + 910, 852), title, colour)
            waited = sum(max(0, min(second, end) - since) for since, end in spans)
            pen.text((x + 886, 44), f"waited {waited:4.1f} s", font=font("SemiBold", 30), fill=colour if number else WHITE, anchor="ra")
            term.draw(pen, x + 24, 100, 25)
        caption(pen, said(t, (0, "The same work, twice: restore a database, migrate it, run a report."), (7, "Already runs up to three commands ahead,\neach in a copy of the last."),
                          (15, "When its guesses are right, the waiting is gone.")),
                f"Real runs on a GitHub test machine, shown {speed} times as fast. A kind case: the commands follow each other quickly.")
        return image
    return length, at


def changed(length=24):
    frames = load("changed.json"); marks = {text: t for t, what, text in frames if what == "m"}
    news = [t for t, what, text in frames if what == "o" and t > marks["ordered"] and "best 2026-07" in text][0]
    term = Term(frames, 92, 10); term.guesses = True
    order = 6.0  # when it comes in, in the film
    # What lies between is as long as it was, save for the wait for the new guess, which is cut.
    seen = order + 5.5
    def at(t):
        second = marks["order"] - order + t
        if t >= seen: second = max(second, news - 0.5 + t - seen)
        else: second = min(second, news - 0.51)
        term.to(second)
        image, pen = canvas(); window(pen, (60, 130, 1860, 600), "you", BLUE); term.draw(pen, 92, 200, 31)
        if t >= order:
            window(pen, (460, 640, 1460, 730)); pen.text((W / 2, 666), "from elsewhere: a big order comes in, for July", font=font("SemiBold", 32), fill=COLOUR["brown"], anchor="ma")
        caption(pen, said(t, (0, "What if something changes while you look?"), (order, "The guess is no longer true, so it is thrown away at once."),
                          (seen, "And worked out anew. On Enter, Already freezes the machine and\nchecks once more. An outdated result is never used."),
                          (seen + 7, "Copies cannot reach the network, so nothing leaves the machine.")), "Real run. The wait for the new guess is shortened.")
        return image
    return length, at


def killed(length=14):
    steps = ("while copying memory", "while the disk is copied", "when the copy is made", "while the machine is held still", "when a yes is given", "when the switch is written down",
             "while the network opens", "while labels are set", "while names move")
    def at(t):
        image, pen = canvas()
        pen.text((W / 2, 90), "What if Already itself is killed, halfway?", font=font("Bold", 56), fill=WHITE, anchor="ma")
        for number, step in enumerate(steps):
            if t < 1 + number * 0.55: break
            x, y = 180 + number % 3 * 540, 260 + number // 3 * 170
            window(pen, (x, y, x + 510, y + 130)); pen.text((x + 28, y + 45), "✓", font=font("monobold", 34), fill=GREEN); pen.text((x + 76, y + 49), step, font=font("Medium", 27), fill=WHITE)
        caption(pen, said(t, (0, "Our tests kill it at nine steps along the way."), (7, "No command was lost halfway or run twice,\nand every copy was cleaned up.")))
        return image
    return length, at


def figures(length=12):
    rows = (("change code, run its tests", "49 to 53% less waiting", GREEN), ("a database migration, until it is right", "19 to 43% less", GREEN),
            ("change C, build it, run it", "22 to 28% less", GREEN), ("looking around", "no difference", DIM))
    readme = open(f"{HERE}/../README.md").read()
    assert all(part in readme for part in ("49 to 53% less", "19 to 43% less", "22 to 28% less"))
    def at(t):
        image, pen = canvas()
        pen.text((W / 2, 110), "Whole work sessions, wrong guesses included", font=font("Bold", 56), fill=WHITE, anchor="ma")
        for number, (what, less, colour) in enumerate(rows):
            y = 270 + number * 125
            pen.text((260, y), what, font=font("Medium", 40), fill=WHITE); pen.text((1660, y - 4), less, font=font("Bold", 46), fill=colour, anchor="ra")
            pen.line((260, y + 82, 1660, y + 82), fill=EDGE, width=2)
        caption(pen, said(t, (0, "And over a day's work? Where you repeat things, it saves\na fifth to a half of the waiting."), (7, "Where you don't, it stays out of the way.")), "Twelve runs on GitHub's test machines, against a plain terminal.")
        return image
    return length, at


def end(length=9):
    def at(t):
        image, pen = canvas()
        pen.text((W / 2, 170), "Already", font=font("Bold", 130), fill=WHITE, anchor="ma")
        pen.text((W / 2, 350), "See what a command does before it does it.", font=font("Medium", 48), fill=GREEN, anchor="ma")
        window(pen, (400, 490, 1520, 690))
        for number, (line, about) in enumerate((("already shop", "for you"), ("already ask shop", "for your AI agent (any that speaks MCP)"))):
            pen.text((450, 530 + number * 66), line, font=font("monobold", 32), fill=WHITE); pen.text((830, 532 + number * 66), about, font=font("Medium", 30), fill=DIM)
        pen.text((W / 2, 790), "github.com/Modemola/Virtax", font=font("SemiBold", 46), fill=BLUE, anchor="ma")
        pen.text((W / 2, 870), "Open source, Apache 2.0. Built on virtax.", font=font("Regular", 30), fill=DIM, anchor="ma")
        return image
    return length, at


SCENES = (opening, agent, how, typing, twice, changed, killed, figures, end)


def make(job):
    number, folder = job
    length, at = SCENES[number]()
    out = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-",
                            "-c:v", "libx264", "-preset", "medium", "-crf", "17", "-pix_fmt", "yuv420p", "-threads", "2", f"{folder}/{number}.mp4"], stdin=subprocess.PIPE)
    count = round(length * FPS)
    for frame in range(count):
        image = at(frame / FPS)
        shade = min(1, (frame + 1) / 8, (count - frame) / 8)  # scenes come and go softly
        if shade < 1: image = Image.blend(Image.new("RGB", (W, H), BACK), image, shade)
        out.stdin.write(image.tobytes())
    out.stdin.close(); assert out.wait() == 0
    return SCENES[number].__name__, length


if __name__ == "__main__":
    wanted = [number for number, scene in enumerate(SCENES) if not sys.argv[2:] or scene.__name__ in sys.argv[2:]]
    with tempfile.TemporaryDirectory() as folder, multiprocessing.Pool(min(len(wanted), os.cpu_count())) as pool:
        lengths = pool.map(make, [(number, folder) for number in wanted], 1)
        open(f"{folder}/list", "w").writelines(f"file {number}.mp4\n" for number in wanted)
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-i", f"{folder}/list", "-c", "copy", "-movflags", "+faststart", sys.argv[1]], check=True)
    print(lengths, sum(length for _, length in lengths), "s")
