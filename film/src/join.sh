#!/bin/sh
# Scenes, voice and music into already-film.mp4. The music steps back while somebody speaks. Loudness in two passes.
set -eu; cd "$(dirname "$0")/../build"; for n in 1 2 3 4 5 6 7 8 9 10; do echo "file scene-$n.mp4"; done > list
ffmpeg -y -loglevel error -i voice.wav -i music.wav -filter_complex "[0]aresample=48000,highpass=f=70,acompressor=threshold=-20dB:ratio=2.5:attack=8:release=120:makeup=3dB,pan=stereo|c0=c0|c1=c0,asplit[v][k];[1]volume=0.62[m];[m][k]sidechaincompress=threshold=0.02:ratio=5:attack=60:release=500[d];[v][d]amix=inputs=2:normalize=0[s]" -map "[s]" -c:a pcm_f32le mix.wav
heard=$(ffmpeg -hide_banner -i mix.wav -af loudnorm=I=-14:TP=-1.5:LRA=11:print_format=json -f null - 2>&1 | sed -n '/^{/,/^}/p'); of() { echo "$heard" | sed -n "s/.*\"$1\" : \"\(.*\)\".*/\1/p"; }
ffmpeg -y -loglevel error -f concat -safe 0 -i list -i mix.wav -af "loudnorm=I=-14:TP=-1.5:LRA=11:measured_I=$(of input_i):measured_TP=$(of input_tp):measured_LRA=$(of input_lra):measured_thresh=$(of input_thresh):offset=$(of target_offset),aresample=48000" -map 0:v -map 1:a -c:v copy -c:a aac -b:a 224k -movflags +faststart -t 171 ../already-film.mp4
cp voice.wav music.wav ..
