#!/bin/sh
# 1.8–1.9: sopimustesti oikeaa Radiopajaa vasten (ei osa oletusajoa: vaatii Radiopajan lähteen ja sen Python-ympäristön).
# Käyttö: RADIOPAJA_KOODI=/polku/radiopaja RADIOPAJA_PYTHON=/polku/venv/bin/python sh tools/testi/aja_radio_sopimus.sh
set -e
cd "$(dirname "$0")/../.."
LOKI=${LOKI:-/tmp/media-testi}
RPD=$(mktemp -d)
mkdir -p "$RPD/data"
printf '%s' testi-radio-avain-123456 > "$RPD/avain"
# Ei kanavia eikä nettihakua: toiveet jäävät odottamaan radiota, eikä testi ota yhteyttä ulos.
# 1.9: podcast ja suora lähetys paikallisesta lähteestä (sopimus_lahde.py, 127.0.0.1 sallittu vain tässä testissä).
printf '{"monitor_on_start": false, "download": false, "allowed_hosts": "127.0.0.1"}' > "$RPD/config.json"
nohup python3 tools/testi/sopimus_lahde.py > "$LOKI/sopimus-lahde.log" 2>&1 &
LPID=$!
RADIOPAJA_ENGINE=1 RADIOPAJA_UI=0 RADIOPAJA_API_KEY_FILE="$RPD/avain" RADIOPAJA_DATA="$RPD/data" RADIOPAJA_PODCASTS="$RPD/podcastit" RADIOPAJA_CONFIG="$RPD/config.json" \
  PYTHONPATH="$RADIOPAJA_KOODI" nohup "$RADIOPAJA_PYTHON" -m radiopaja.main --host 127.0.0.1 --port 9971 > "$LOKI/radiopaja-oikea.log" 2>&1 &
RPID=$!
trap 'kill $RPID $LPID 2>/dev/null; rm -rf "$RPD"' EXIT
for i in $(seq 1 40); do curl -fs http://127.0.0.1:9971/api/health > /dev/null && break; sleep 0.25; done
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
TESTI_RADIO=1 TESTI_RADIO_URL=http://127.0.0.1:9971 \
  TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja" \
  sh tools/testi/kaynnista.sh
python3 tools/testi/radio_sopimus_testi.py
