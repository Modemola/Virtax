# The film

`already-film.mp4`: 2:51, 1920 by 1080, 60 frames a second. To make all of it again:

    pip install pyte pillow numpy soundfile kokoro-onnx
    npm i -g playwright && npx playwright install chromium
    KOKORO=<folder with model.onnx and voices.bin> film/make.sh

It also needs `ffmpeg` and Node. `SCALE=0.75 STEP=2 film/make.sh` makes a quick preview; `SCALE=2` renders at 3840 by 2160. Only scenes
that changed are rendered again.

- `src/terms.py` turns `demo/recordings` into what each terminal shows at each frame. No line of a terminal is written in this folder.
- `src/slab.js` is a machine: 5,138 blocks, drawn in one go and moved by the graphics card. `src/stage.js` is the room and the lens.
- `src/scenes.js` holds the ten scenes. Each draws its second from that second alone, so every render is the same.
- `src/voice.json` is what is said, and when. To put in a voice of your own, record over `voice.wav` (171 s), save it as
  `build/voice.wav`, and run `sh film/src/join.sh`.

What is from where, and under which licence: `CREDITS.md`.
