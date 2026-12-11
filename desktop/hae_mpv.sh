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
# zip-purku: unzip, tai Python (Windowsin CI-koneella unzipia ei aina ole).
pura() {  # pura <zip> <kohde> [tiedostot...]
  z=$1; k=$2; shift 2
  if command -v unzip >/dev/null 2>&1; then unzip -q -o "$z" "$@" -d "$k"; return; fi
  PY=$(command -v python3 || command -v python)
  "$PY" -c 'import sys,zipfile
z=zipfile.ZipFile(sys.argv[1]); n=sys.argv[3:] or z.namelist()
[z.extract(x, sys.argv[2]) for x in n]' "$z" "$k" "$@"
}
T=$(mktemp -d)
curl -fsSL --retry 3 -o "$T/$F" "https://github.com/mpv-player/mpv/releases/download/v$V/$F"
echo "$S  $T/$F" | shasum -a 256 -c - 2>/dev/null || echo "$S  $T/$F" | sha256sum -c -
case "$1" in
  windows)
    rm -rf mpv/windows && mkdir -p mpv/windows
    pura "$T/$F" mpv/windows mpv.exe LICENSE.GPL ;;
  macos-*)
    rm -rf mpv/macos && mkdir -p mpv/macos
    pura "$T/$F" "$T/x"
    tar xzf "$T/x/mpv.tar.gz" -C mpv/macos
    [ -x mpv/macos/mpv.app/Contents/MacOS/mpv ] ;;
esac
rm -rf "$T"
echo "mpv $V ($1) valmis: $(ls mpv)"
