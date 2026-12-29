#!/bin/sh
# Makes the whole film again: film/make.sh   (see README.md for what it needs)
set -eu; cd "$(dirname "$0")"; mkdir -p build; [ -d node_modules ] || npm ci
python3 src/terms.py > /dev/null; sh src/build.sh
python3 src/voice.py; python3 src/sound.py
node src/all.js "${SCALE:-1}" "${STEP:-1}"
sh src/join.sh
node src/thumbnail.js
