#!/bin/sh
# CI (installer-e2e ja tv-e2e): asentaa tämän muutoksen kuvat asennusohjelmalla, kuten käyttäjä, ja odottaa Jellyfiniä.
# Media: $RUNNER_TEMP/media, asennus: $RUNNER_TEMP/deplex, asennustunniste: $RUNNER_TEMP/tunniste.
# KUVAT=sha-abc1234: aiemman muutoksen kuvat (testin kehitykseen).
set -eu
cd "$(dirname "$0")/../.."
mkdir -p "$RUNNER_TEMP/media/movies" "$RUNNER_TEMP/media/shows" "$RUNNER_TEMP/media/music"
chmod -R a+rX "$RUNNER_TEMP/media"
TAG="${KUVAT:-sha-$(echo "$GITHUB_SHA" | cut -c1-7)}"
DEPLEX_IMAGE_BASE="ghcr.io/$GITHUB_REPOSITORY_OWNER" sh deploy/install.sh --compose deploy/compose.yaml \
  --version "$TAG" --dir "$RUNNER_TEMP/deplex" --media "$RUNNER_TEMP/media" --yes --no-browser > "$RUNNER_TEMP/asennus.txt" 2>&1 \
  || { cat "$RUNNER_TEMP/asennus.txt"; exit 1; }
cat "$RUNNER_TEMP/asennus.txt"
sed -nE 's/^.*Setup token \(asked on the first screen\): ([A-Za-z0-9_-]{20,}).*$/\1/p' "$RUNNER_TEMP/asennus.txt" | head -1 > "$RUNNER_TEMP/tunniste"
[ -s "$RUNNER_TEMP/tunniste" ]
TILA="$RUNNER_TEMP/tila.json"
curl -fsS http://localhost:8080/api/setup/status | grep -q '"needsSetup":true'
# Jellyfin migrates its database on the first start; the wizard's engine step waits for it the same way.
for _ in $(seq 1 90); do
  curl -fsS http://localhost:8080/api/setup/status > "$TILA" || true
  grep -q '"ready":true' "$TILA" && break
  sleep 2
done
cat "$TILA"
grep -q '"jellyfin":{"error":null,"ready":true' "$TILA"
