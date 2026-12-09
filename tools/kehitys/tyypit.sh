#!/bin/sh
# 0.21.4: tuottaa selaimen TypeScript-tyypit ytimen pyyntörungoista (ts-rs) kansioon web/src/lib/gen.
#   sh tools/kehitys/tyypit.sh          kirjoittaa tyypit uudelleen
#   sh tools/kehitys/tyypit.sh --check  CI: epäonnistuu, jos tallennetut tyypit eivät vastaa ytimen rakenteita
set -eu
cd "$(dirname "$0")/../.."
GEN="$PWD/web/src/lib/gen"
OUT="$GEN"
if [ "${1:-}" = "--check" ]; then
  OUT=$(mktemp -d)
fi
rm -rf "$OUT"
mkdir -p "$OUT"
TS_RS_LARGE_INT=number TS_RS_EXPORT_DIR="$OUT" cargo test --locked -q -p core-api --features ts export_bindings >/dev/null
if [ "${1:-}" = "--check" ]; then
  if ! diff -r "$GEN" "$OUT"; then
    echo "web/src/lib/gen ei vastaa ytimen rakenteita: aja sh tools/kehitys/tyypit.sh ja lisää muutokset." >&2
    exit 1
  fi
  echo "TypeScript-tyypit ajan tasalla ($(ls "$GEN" | wc -l) tiedostoa)."
fi
