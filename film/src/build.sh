#!/bin/sh
# Puts the page that draws the film into build/.
set -eu; cd "$(dirname "$0")/.."; mkdir -p build/fonts
npx esbuild src/main.js --bundle --minify --format=iife --outfile=build/main.js --log-level=warning
cp ../site/fonts/*.woff2 build/fonts/; for w in 400 700; do cp "node_modules/@fontsource/jetbrains-mono/files/jetbrains-mono-latin-$w-normal.woff2" "build/fonts/mono$w.woff2"; done
echo '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#090d2b;overflow:hidden}canvas{position:absolute;left:0;top:0}</style><canvas id="back"></canvas><canvas id="front"></canvas><script src="main.js"></script>' > build/index.html
