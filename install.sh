#!/bin/sh
# Puts the last released `already` in ~/.local/bin: one program, for Linux on x86-64 or arm64 and for Macs with Apple silicon.
set -eu
case "$(uname -sm)" in
"Linux x86_64") name=already ;;
"Linux aarch64" | "Linux arm64") name=already-linux-arm64 ;;
"Darwin arm64") name=already-macos-arm64 ;;
*) echo "there is no program for $(uname -sm): only for Linux on x86-64 or arm64, and for Macs with Apple silicon" >&2; exit 1 ;;
esac
from=${ALREADY_FROM:-https://github.com/Modemola/Virtax/releases/latest/download}
to=${ALREADY_TO:-$HOME/.local/bin}
new=$(mktemp -d); trap 'rm -rf "$new"' EXIT
curl -fsSL "$from/$name" -o "$new/$name" || { echo "no released program to be had; the README says how to build it" >&2; exit 1; }
curl -fsSL "$from/$name.sha256" -o "$new/$name.sha256"
if command -v sha256sum >/dev/null; then sum="sha256sum"; else sum="shasum -a 256"; fi
(cd "$new" && $sum -c "$name.sha256" >/dev/null) || { echo "what was downloaded is not whole; nothing was installed" >&2; exit 1; }
mkdir -p "$to"; install -m 755 "$new/$name" "$to/already"
"$to/already" --version
case ":$PATH:" in *":$to:"*) ;; *) echo "Add $to to your PATH." ;; esac
