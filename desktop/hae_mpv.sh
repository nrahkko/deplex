#!/bin/sh
# Hakee mpv:n virallisen käännöksen paketoitavaksi Mac- ja Windows-sovelluksen mukaan (0.24.0). Versio ja SHA-256
# on lukittu: muuttunut tai vaihdettu tiedosto pysäyttää käännöksen.
# Käyttö: sh hae_mpv.sh windows | macos-arm | macos-intel
set -eu
V=0.42.0
cd "$(dirname "$0")"
case "${1:-}" in
  windows)     F=mpv-v$V-x86_64-w64-mingw32-full.zip; S=c7d4ff6a67dd33659f71d81efa56335fea2213c7522fd67235f3abf0d9ea1dbd ;;
  macos-arm)   F=mpv-v$V-macos-15-arm.zip;            S=be1b8d2445e6880860869c080b8710dee189721f1fa4689840db6a2c10d7be69 ;;
  macos-intel) F=mpv-v$V-macos-15-intel.zip;          S=2d2f34350ff844b6014c35f21ca142937275e19c0c673150a8564fcd2f3bfa14 ;;
  *) echo "käyttö: $0 windows|macos-arm|macos-intel" >&2; exit 2 ;;
esac
T=$(mktemp -d)
curl -fsSL --retry 3 -o "$T/$F" "https://github.com/mpv-player/mpv/releases/download/v$V/$F"
echo "$S  $T/$F" | shasum -a 256 -c - 2>/dev/null || echo "$S  $T/$F" | sha256sum -c -
case "$1" in
  windows)
    rm -rf mpv/windows && mkdir -p mpv/windows
    unzip -q -o "$T/$F" mpv.exe LICENSE.GPL -d mpv/windows ;;
  macos-*)
    rm -rf mpv/macos && mkdir -p mpv/macos
    unzip -q -o "$T/$F" -d "$T/x"
    tar xzf "$T/x/mpv.tar.gz" -C mpv/macos
    [ -x mpv/macos/mpv.app/Contents/MacOS/mpv ] ;;
esac
rm -rf "$T"
echo "mpv $V ($1) valmis: $(ls mpv)"
