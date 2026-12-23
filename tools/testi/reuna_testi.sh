#!/bin/sh
# Edge end-to-end test (0.8.0): builds deploy/edge (or uses EDGE_IMAGE), starts compose.edge.yaml with Pebble and a
# stand-in for Deplex, and checks:
#   R1 http redirects to https
#   R2 a certificate is issued by the ACME server (Pebble) and https reaches the service behind
#   R3 the bouncer plugin is loaded from the image (no download) and CrowdSec registers both bouncers
#   R4 an address banned in CrowdSec gets 403; after the ban is removed, 200 again
#   R5 Deplex's read-only key can read the ban list but cannot write decisions
#   R6 behind another proxy (0.42.1): the PROXY protocol is ignored by default and believed only from the address in
#      DEPLEX_EDGE_PROXY_PROTOCOL; the certificate then comes with the TLS challenge
# Ports: REUNA_HTTP (default 18080) and REUNA_HTTPS (18443) on 127.0.0.1.
set -eu
JUURI=$(cd "$(dirname "$0")/../.." && pwd)
T=$(mktemp -d)
HTTP=${REUNA_HTTP:-18080}
HTTPS=${REUNA_HTTPS:-18443}
HOST=media.reunatesti.example
P="docker compose -p deplexreunatesti --project-directory $T -f $JUURI/deploy/compose.edge.yaml -f $T/compose.testi.yaml"
VIRHEET=0
ok() { echo "  OK $1"; }
virhe() { echo "  VIRHE $1"; VIRHEET=$((VIRHEET + 1)); }
tarkista() { if eval "$2"; then ok "$1"; else virhe "$1"; fi; }
siivoa() { [ "${REUNA_JATA:-}" = 1 ] || $P down -v >/dev/null 2>&1 || true; rm -rf "$T"; }
trap siivoa EXIT

if [ -z "${EDGE_IMAGE:-}" ]; then
  docker build -q -t deplex-edge:testi "$JUURI/deploy/edge" >/dev/null
fi
cp "$JUURI/tools/testi/reuna/compose.testi.yaml" "$T/"
c=$(docker create ghcr.io/letsencrypt/pebble:2.10.3)
docker cp "$c:/test/certs/pebble.minica.pem" "$T/pebble.minica.pem" >/dev/null
docker rm "$c" >/dev/null
cat > "$T/.env" <<EOT
DEPLEX_HOST=$HOST
DEPLEX_EDGE_BOUNCER_KEY=$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')
DEPLEX_EDGE_READ_KEY=$(od -An -tx1 -N24 /dev/urandom | tr -d ' \n')
DEPLEX_EDGE_ACME_CA=https://pebble:14000/dir
DEPLEX_EDGE_HTTP_PORT=127.0.0.1:$HTTP
DEPLEX_EDGE_HTTPS_PORT=127.0.0.1:$HTTPS
DEPLEX_CROWDSEC_OFFLINE=true
EOT
READ_KEY=$(sed -n 's/^DEPLEX_EDGE_READ_KEY=//p' "$T/.env")
$P up -d >/dev/null 2>&1 || { $P up -d; exit 1; }

echo "R1. http → https"
url() { curl -s -o /dev/null -w "$1" --resolve "$HOST:$HTTP:127.0.0.1" --resolve "$HOST:$HTTPS:127.0.0.1" "$2"; }
for i in $(seq 1 30); do [ "$(url '%{http_code}' "http://$HOST:$HTTP/")" = 301 ] && break; sleep 1; done
tarkista "uudelleenohjaus https:ään" '[ "$(url "%{http_code} %{redirect_url}" "http://$HOST:$HTTP/x")" = "301 https://$HOST/x" ]'

echo "R2. Varmenne ja https"
myontaja=""
for i in $(seq 1 60); do
  myontaja=$(echo | openssl s_client -connect "127.0.0.1:$HTTPS" -servername "$HOST" 2>/dev/null | openssl x509 -noout -issuer 2>/dev/null || true)
  case "$myontaja" in *Pebble*) break ;; esac
  sleep 2
done
tarkista "varmenne ACME-palvelimelta ($myontaja)" 'case "$myontaja" in *Pebble*) true ;; *) false ;; esac'
koodi=$(curl -s -o "$T/vastaus" -w '%{http_code}' -k --resolve "$HOST:$HTTPS:127.0.0.1" "https://$HOST:$HTTPS/api/health" || true)
tarkista "https välittää palvelulle (koodi $koodi)" '[ "$koodi" = 200 ] && grep -q "Hostname" "$T/vastaus"'
tarkista "X-Real-Ip välitetään palvelulle" 'grep -qi "^X-Real-Ip:" "$T/vastaus"'
tarkista "HSTS-otsake" 'curl -s -k -D - -o /dev/null --resolve "$HOST:$HTTPS:127.0.0.1" "https://$HOST:$HTTPS/" | grep -qi "^strict-transport-security: max-age=31536000"'

echo "R3. Lisäosa ja CrowdSec"
tarkista "lisäosa ladattu paikallisesti, ei virheitä" '! $P logs deplex-edge 2>&1 | grep -qiE "plugin.*(error|unable)|unable to set up plugins"'
for i in $(seq 1 60); do $P exec -T deplex-crowdsec cscli bouncers list -o raw 2>/dev/null | grep -q deplex && break; sleep 2; done
bouncerit=$($P exec -T deplex-crowdsec cscli bouncers list -o raw 2>/dev/null || true)
tarkista "kaksi bounceria (traefik, deplex)" 'echo "$bouncerit" | grep -q "^traefik," && echo "$bouncerit" | grep -q "^deplex,"'
for i in $(seq 1 30); do $P exec -T deplex-crowdsec cscli metrics show acquisition 2>/dev/null | grep -q "access.log" && break; curl -s -o /dev/null -k --resolve "$HOST:$HTTPS:127.0.0.1" "https://$HOST:$HTTPS/" || true; sleep 2; done
tarkista "CrowdSec lukee Traefikin lokia" '$P exec -T deplex-crowdsec cscli metrics show acquisition 2>/dev/null | grep -q "access.log"'

echo "R4. Esto"
osoite=$($P exec -T deplex-edge sh -c 'tail -n 1 /logs/access.log' | awk '{print $1}')
tarkista "pääsylokissa asiakkaan osoite ($osoite)" '[ -n "$osoite" ]'
$P exec -T deplex-crowdsec cscli decisions add --ip "$osoite" --duration 5m --reason reunatesti >/dev/null
koodi=""
for i in $(seq 1 45); do
  koodi=$(curl -s -o /dev/null -w '%{http_code}' -k --resolve "$HOST:$HTTPS:127.0.0.1" "https://$HOST:$HTTPS/" || true)
  [ "$koodi" = 403 ] && break
  sleep 2
done
tarkista "estetty osoite saa 403 (koodi $koodi)" '[ "$koodi" = 403 ]'
$P exec -T deplex-crowdsec cscli decisions delete --ip "$osoite" >/dev/null
for i in $(seq 1 45); do
  koodi=$(curl -s -o /dev/null -w '%{http_code}' -k --resolve "$HOST:$HTTPS:127.0.0.1" "https://$HOST:$HTTPS/" || true)
  [ "$koodi" = 200 ] && break
  sleep 2
done
tarkista "eston poiston jälkeen 200 (koodi $koodi)" '[ "$koodi" = 200 ]'

echo "R5. Deplexin lukuavain"
lapi() { docker run --rm --network deplexreunatesti_deplex-edge curlimages/curl:8.11.1 -s -o /dev/null -w '%{http_code}' "$@"; }
tarkista "lukuavain lukee estot" '[ "$(lapi -H "X-Api-Key: $READ_KEY" http://deplex-crowdsec:8080/v1/decisions)" = 200 ]'
tarkista "väärä avain hylätään" '[ "$(lapi -H "X-Api-Key: vaara" http://deplex-crowdsec:8080/v1/decisions)" = 403 ]'
tarkista "lukuavaimella ei voi lisätä estoja" '[ "$(lapi -X POST -H "X-Api-Key: $READ_KEY" -H "Content-Type: application/json" -d "[]" http://deplex-crowdsec:8080/v1/alerts)" != 200 ] && [ "$(lapi -X POST -H "X-Api-Key: $READ_KEY" -H "Content-Type: application/json" -d "[]" http://deplex-crowdsec:8080/v1/alerts)" != 201 ]'

echo "R6. Toisen välityspalvelimen takana (PROXY-protokolla)"
sarja() { echo | openssl s_client -connect "127.0.0.1:$HTTPS" -servername "$HOST" 2>/dev/null | openssl x509 -noout -issuer -serial 2>/dev/null | tr "\n" " " || true; }
kavija() { curl -s -k "$@" --resolve "$HOST:$HTTPS:127.0.0.1" "https://$HOST:$HTTPS/" | tr -d '\r' | sed -n 's/^X-Real-Ip: //p'; }
tarkista "oletus: väärennettyä osoitetta ei uskota" '[ "$(kavija --haproxy-protocol --haproxy-clientip 203.0.113.9)" != 203.0.113.9 ] && [ -n "$(kavija)" ]'
{ echo "DEPLEX_EDGE_PROXY_PROTOCOL=$osoite"; echo "DEPLEX_EDGE_CHALLENGE=tlschallenge=true"; } >> "$T/.env"
vanha=$(sarja)
$P exec -T deplex-edge rm /data/acme.json
$P up -d deplex-edge >/dev/null 2>&1
n=""
for i in $(seq 1 60); do n=$(kavija --haproxy-protocol --haproxy-clientip 203.0.113.9 || true); [ "$n" = 203.0.113.9 ] && break; sleep 2; done
tarkista "luotettu osoite: kävijän osoite välittyy ($n)" '[ "$n" = 203.0.113.9 ]'
tarkista "kävijän osoite myös pääsylokissa (CrowdSec)" '$P exec -T deplex-edge sh -c "tail -n 3 /logs/access.log" | grep -q "^203.0.113.9 "'
tarkista "ilman PROXY-otsaketta yhteys toimii yhä" '[ -n "$(kavija)" ]'
uusi=""
for i in $(seq 1 45); do uusi=$(sarja); case "$uusi" in *Pebble*) [ "$uusi" != "$vanha" ] && break ;; esac; sleep 2; done
tarkista "uusi varmenne TLS-haasteella (portti 443)" 'case "$uusi" in *Pebble*) [ "$uusi" != "$vanha" ] ;; *) false ;; esac'
sed -i.x '/^DEPLEX_EDGE_PROXY_PROTOCOL=/d' "$T/.env"; echo "DEPLEX_EDGE_PROXY_PROTOCOL=198.51.100.7" >> "$T/.env"
$P up -d deplex-edge >/dev/null 2>&1
n=""; for i in $(seq 1 30); do n=$(kavija || true); [ -n "$n" ] && break; sleep 2; done
tarkista "muualta tulevaa otsaketta ei uskota" '[ -n "$n" ] && [ "$(kavija --haproxy-protocol --haproxy-clientip 203.0.113.9)" != 203.0.113.9 ]'

echo
if [ "$VIRHEET" = 0 ]; then echo "Reuna toimii."; else echo "EPÄONNISTUI: $VIRHEET"; $P logs --tail 40 deplex-edge deplex-crowdsec; exit 1; fi
