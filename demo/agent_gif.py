"""Draws demo/agent.json: the agent on the left, the person on the right. Long waits are shortened, and the picture says so.

    pip install pyte pillow; python3 demo/agent_gif.py demo/agent.json demo/agent.gif [until_second]
"""
import json, sys

import pyte
from PIL import Image, ImageDraw, ImageFont

FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
plain, bold = ImageFont.truetype(FONT, 15), ImageFont.truetype(FONT.replace("Mono.", "Mono-Bold."), 15)
frames = json.load(open(sys.argv[1]))
until = float(sys.argv[3]) if len(sys.argv) > 3 else frames[-1][0]
WIDE, HIGH, LONGEST = {"agent": 66, "person": 92}, 34, 2.5
COLOUR = {"default": (225, 230, 236), "red": (255, 110, 110), "green": (120, 220, 160), "brown": (240, 200, 110)}
screens = {side: pyte.HistoryScreen(wide, HIGH, history=2000) for side, wide in WIDE.items()}
streams = {side: pyte.Stream(screen) for side, screen in screens.items()}


def draw(at):
    left = {"agent": 14, "person": 14 + WIDE["agent"] * 9 + 24}
    image = Image.new("RGB", (left["person"] + WIDE["person"] * 9 + 14, HIGH * 19 + 78), (16, 20, 28))
    pen = ImageDraw.Draw(image)
    pen.text((left["agent"], 10), "the agent (a real model, choosing its commands)", font=bold, fill=(140, 170, 255))
    pen.text((left["person"], 10), "you, at `already ask`", font=bold, fill=(140, 170, 255))
    pen.line((left["person"] - 12, 8, left["person"] - 12, HIGH * 19 + 44), fill=(60, 68, 82))
    for side, screen in screens.items():
        for y in range(HIGH):
            for x, one in screen.buffer[y].items():
                if one.data.strip():
                    pen.text((left[side] + x * 9, 38 + y * 19), one.data, font=bold if one.bold else plain, fill=COLOUR.get(one.fg, COLOUR["default"]))
    pen.text((14, HIGH * 19 + 52), f"{at:5.1f} s   waits over {LONGEST} s are shortened; the person's answers are scripted", font=plain, fill=(130, 140, 155))
    return image


images, times, last = [], [], None
for number, (at, side, text) in enumerate(frames):
    if at > until: break
    streams[side].feed(text.replace("\r\n", "\n").replace("\n", "\r\n"))
    ahead = frames[number + 1][0] if number + 1 < len(frames) else at + 4
    if ahead - at < 0.08: continue  # drawn with the next
    now = [screen.display for screen in screens.values()]
    wait = int(min(ahead - at, LONGEST) * 1000)
    if now == last: times[-1] = min(times[-1] + wait, int(LONGEST * 1000)); continue
    images.append(draw(at).quantize(48)); times.append(wait); last = [list(it) for it in now]
times[-1] = 5000
images[0].save(sys.argv[2], save_all=True, append_images=images[1:], duration=times, loop=0, optimize=True)
images[len(images) // 3].convert("RGB").save(sys.argv[2] + ".png")
print(len(images), "pictures,", sum(times) / 1000, "s")
