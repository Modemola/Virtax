#!/bin/sh
# Puts the last released `already` in ~/.local/bin: one program, for Linux on x86-64.
set -eu
[ "$(uname -sm)" = "Linux x86_64" ] || { echo "only for Linux on x86-64" >&2; exit 1; }
from=https://github.com/Modemola/Virtax/releases/latest/download
to=${ALREADY_TO:-$HOME/.local/bin}
new=$(mktemp -d); trap 'rm -rf "$new"' EXIT
curl -fsSL "$from/already" -o "$new/already" || { echo "no released program to be had; the README says how to build it" >&2; exit 1; }
curl -fsSL "$from/already.sha256" -o "$new/already.sha256"
(cd "$new" && sha256sum -c already.sha256 >/dev/null)
mkdir -p "$to"; install -m 755 "$new/already" "$to/already"
"$to/already" --version
case ":$PATH:" in *":$to:"*) ;; *) echo "Add $to to your PATH." ;; esac
