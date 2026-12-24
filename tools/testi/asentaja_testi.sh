#!/bin/sh
# 0.5: install.sh ilman Dockeria. Docker korvataan jäljitelmällä, joka kirjaa kutsut ja käynnistää `up`-kutsussa pienen
# palvelimen, joka vastaa /api/setup/status-kyselyyn kuten ydin; `docker logs deplex` tulostaa asennustunnisteen.
# Julkaisu luetaan paikallisesta kansiosta (file://), joten tarkistussumman tarkistus testataan oikeasti.
#
#   T1 ensiasennus: .env (versio, media, portti, satunnainen salasana, oikeudet 600), compose.yaml, pull + up, tunniste
#   T2 uudelleenajo samalla versiolla: ei kysymyksiä, salasana säilyy
#   T3 päivitys uuteen versioon: DEPLEX_VERSION vaihtuu, salasana ja media säilyvät, vanha compose talteen
#   T4 väärä tarkistussumma: keskeytyy, mitään ei muuteta
#   T5 Docker puuttuu / ei käynnissä / Compose puuttuu: selkeä virhe
#   T6 mediakansio puuttuu, --yes ilman --mediaa: selkeä virhe
#   T7 käyttöönotto jo tehty: ei tunnistetta, kerrotaan osoite
#   T8 toisen kansion deplex-kontti: keskeytyy ja kertoo kansion
#   T9 alle 4 prosessoria: DEPLEX_JELLYFIN_CPUS = prosessorien määrä (CI:n aito asennus löysi tämän)
#   T12 lisälevyt (0.9.0): --media-extra → DEPLEX_MEDIA_PATH_2…4, päivityksessä lisäys, sama kansio kerran, enintään kolme
#   T13 aiemman asennuksen levyt (0.10.1): ensiasennus pysähtyy ennen .env:iä, päivitys ei
#   T14 lähiverkko-osoite (0.10.1): DEPLEX_LAN_URL ja loppuohje (Linux), ei verkkotunnustasolla
#   T15 Radiopaja (0.15.0): muistutus, kolme osaa (--radio-recording/-live/-podcasts), avain, COMPOSE_FILE
#   T16 lisäosat jälkikäteen (0.16.0): --add-overlay/--remove-overlay, käsin lisätyt säilyvät päivityksessä ja
#       Radiopajan vaihdossa, tiedostot päivittyvät julkaisusta, oma tiedosto säilyy, asetusta vaativa lisäys perutaan
#   T17 päivitys (0.18.0): tietokannan varmuuskopio ennen version vaihtoa (5 uusinta, --no-backup, virhe ei muuta
#       mitään, sammunut kanta käynnistetään), asennustapa ja -kansio .enviin, puuttuva lisätiedosto palauttaa COMPOSE_FILEn
#   T19 oma välityspalvelin (0.21.1): DEPLEX_PROXY_HOST (gateway tai osoite), kotiverkot verkkotunnustasolla,
#       Caddy-esimerkki loppuohjeessa, ristiriitaiset valinnat hylätään, kotitasolle palatessa luotto pois
#   T20 kotitasolta omaan välityspalvelimeen jälkikäteen (0.21.2)
#   T21 tekoäly (0.38.0): ei koskaan itsestään (ensiasennus kysyy, oletus ei; päivitys ei kysy eikä lisää), --ai on
#       lisää compose.ai.yaml:n, päivitys säilyttää, --ai off poistaa lisätiedoston ja mallin taltion
#   T18 putki (0.18.1): `curl … | sh` -päivitys menee loppuun, vaikka docker compose exec lukisi vakiosyötteen
#   T22 tarkistus (0.42.0): --check ei muuta eikä lataa mitään, puutteet FAIL-riveinä ja koodi 1
#   T23 deplex-doctor (0.42.0): raportti ilman salaisuuksia, nimiä, osoitteita ja polkuja
# KIELI=ps ajaa samat testit Windowsin install.ps1:lle (pwsh; CI:ssä Linuxilla).
set -u
JUURI=$(cd "$(dirname "$0")/../.." && pwd)
ASENNA="$JUURI/deploy/install.sh"
T=$(mktemp -d)
trap 'pkill -f "asentaja_vale_palvelin" 2>/dev/null; rm -rf "$T"' EXIT
VIRHEET=0
ok() { printf '  OK  %s\n' "$1"; }
virhe() { printf '  VIRHE %s\n' "$1"; VIRHEET=$((VIRHEET + 1)); }
tarkista() { if eval "$2"; then ok "$1"; else virhe "$1"; fi; }

PORTTI=18431
mkdir -p "$T/bin" "$T/media/movies" "$T/julkaisu/download/v9.0.0" "$T/julkaisu/download/v9.1.0" "$T/julkaisu/download/v9.2.0"
for v in v9.0.0 v9.1.0; do
  sed "s/^name: deplex/name: deplex # $v/" "$JUURI/deploy/compose.yaml" > "$T/julkaisu/download/$v/compose.yaml"
  for o in "$JUURI"/deploy/compose.*.yaml; do sed "1s/^/# $v\n/" "$o" > "$T/julkaisu/download/$v/$(basename "$o")"; done
  (cd "$T/julkaisu/download/$v" && sha256sum compose*.yaml > SHA256SUMS)
done
cp "$JUURI/deploy/compose.yaml" "$T/julkaisu/download/v9.2.0/compose.yaml"
echo "0000000000000000000000000000000000000000000000000000000000000000  compose.yaml" > "$T/julkaisu/download/v9.2.0/SHA256SUMS"

# Jäljitelmä: TILA=asennus|valmis, VIERAS=<kansio> (toisen asennuksen kontti), VANHA_LEVY (aiemman asennuksen levy),
# EI_DOCKERIA, EI_AJOSSA, EI_COMPOSEA
cat > "$T/bin/docker" <<EOF
#!/bin/sh
echo "docker \$*" >> "$T/kutsut"
[ -z "\${EI_AJOSSA:-}" ] || { [ "\$1" = info ] && { echo "Cannot connect to the Docker daemon" >&2; exit 1; }; }
case "\$1" in
  info) case "\$*" in *NCPU*) echo "\${NCPU:-8}" ;; *) echo ok ;; esac ;;
  inspect) [ -n "\${VIERAS:-}" ] && [ "\$4" = deplex ] && echo "\$VIERAS" || exit 1 ;;
  network) [ -z "\${EI_VERKKOA:-}" ] || exit 1 ;;
  volume) [ -n "\${VANHA_LEVY:-}" ] || exit 1 ;;
  logs) echo '{"fields":{"message":"ASENNUS KESKEN: Setup token: Tunniste_123-abc"}}' ;;
  compose)
    case "\$2" in
      version) [ -z "\${EI_COMPOSEA:-}" ] || exit 1; echo "Docker Compose version v2" ;;
      config) [ -z "\${CONFIG_VIRHE:-}" ] || { echo "required variable DEPLEX_TEKSTI_LAHDE is missing a value" >&2; exit 1; } ;;
      ps) [ -n "\${KANTA_SEIS:-}" ] || echo abc123 ;;
      exec) [ -z "\${PUTKI:-}" ] || cat >/dev/null; case "\$*" in *pg_dump*) [ -z "\${VARMISTUS_VIRHE:-}" ] || exit 1 ;; esac ;;
      cp) eval "kohde=\\\${\$#}"; printf 'PGDMP-testi' > "\$kohde" ;;
      up) TILA=\${TILA:-asennus} python3 -c 'import http.server,os,sys
t=os.environ["TILA"]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        b=("{\"needsSetup\":%s}" % ("true" if t=="asennus" else "false")).encode()
        s.send_response(200); s.send_header("Content-Type","application/json"); s.end_headers(); s.wfile.write(b)
    def log_message(s,*a): pass
http.server.HTTPServer(("127.0.0.1",int(sys.argv[1])),H).serve_forever()' $PORTTI asentaja_vale_palvelin >/dev/null 2>&1 &
         sleep 0.5 ;;
    esac ;;
esac
exit 0
EOF
chmod +x "$T/bin/docker"
# ip-jäljitelmä: koneen osoite on yksityinen, JULKINEN_IP=<osoite> lisää julkisen (vuokrapalvelin).
cat > "$T/bin/ip" <<'EOF2'
#!/bin/sh
case "$*" in *route*) echo "1.1.1.1 via 192.168.1.1 dev eth0 src 192.168.1.20 uid 1000"; exit 0 ;; esac
echo "2: eth0    inet 192.168.1.20/24 brd 192.168.1.255 scope global eth0"
echo "3: tailscale0    inet 100.101.5.6/32 scope global tailscale0"
[ -z "${JULKINEN_IP:-}" ] || echo "4: ens3    inet $JULKINEN_IP/24 scope global ens3"
EOF2
chmod +x "$T/bin/ip"
PATH="$T/bin:$PATH"; export PATH
lopeta_palvelin() { pkill -f asentaja_vale_palvelin 2>/dev/null; sleep 0.2; }
KIELI=${KIELI:-sh}
# COMPOSE_FILE-erotin (Linux ja macOS ':'; PowerShell-asentaja käyttää Windowsilla ';').
EROTIN=:
aja() {
  if [ "$KIELI" = ps ]; then
    set -- $(for a in "$@"; do case "$a" in --version) echo -Version ;; --media) echo -Media ;; --yes) echo -Yes ;; --access) echo -Access ;; --bind) echo -Bind ;; --vpn-network) echo -VpnNetwork ;; --home-network) echo -HomeNetwork ;; --proxy-host) echo -ProxyHost ;; --proxy) echo -Proxy ;; --domain) echo -Domain ;; --email) echo -Email ;; --edge-behind) echo -EdgeBehind ;; --traefik-network) echo -TraefikNetwork ;; --media-extra) echo -MediaExtra ;; --radio) echo -Radio ;; --radio-recording) echo -RadioRecording ;; --radio-live) echo -RadioLive ;; --radio-podcasts) echo -RadioPodcasts ;; --add-overlay) echo -AddOverlay ;; --remove-overlay) echo -RemoveOverlay ;; --ai) echo -AI ;; --no-backup) echo -NoBackup ;; --check) echo -Check ;; *) echo "$a" ;; esac; done)
    DEPLEX_RELEASES_URL="file://$T/julkaisu" pwsh -NoProfile -NonInteractive -File "$JUURI/deploy/install.ps1" -Dir "$T/deplex" -Port $PORTTI -NoBrowser "$@" > "$T/tuloste" 2>&1
  else
    DEPLEX_RELEASES_URL="file://$T/julkaisu" sh "$ASENNA" --dir "$T/deplex" --port $PORTTI --no-browser "$@" > "$T/tuloste" 2>&1
  fi
  echo $? > "$T/koodi"; lopeta_palvelin
}
koodi() { cat "$T/koodi"; }
env_arvo() { sed -n "s/^$1=//p" "$T/deplex/.env"; }

echo "T1. Ensiasennus"
aja --version v9.0.0 --media "$T/media" --yes
tarkista "valmistuu (koodi 0)" '[ "$(koodi)" = 0 ]'
tarkista "versio .env:ssä ilman v-kirjainta" '[ "$(env_arvo DEPLEX_VERSION)" = 9.0.0 ]'
tarkista "mediakansio" '[ "$(env_arvo DEPLEX_MEDIA_PATH)" = "$(cd "$T/media" && pwd)" ]'
tarkista "portti" '[ "$(env_arvo DEPLEX_PORT)" = $PORTTI ]'
PW1=$(env_arvo POSTGRES_PASSWORD)
tarkista "satunnainen salasana (48 heksamerkkiä)" 'printf %s "$PW1" | grep -qE "^[0-9a-f]{48}$"'
[ "$KIELI" = ps ] || tarkista ".env vain omistajalle (600)" '[ "$(stat -c %a "$T/deplex/.env")" = 600 ]'
tarkista "compose.yaml tarkistettu ja kopioitu" 'grep -q "Release v9.0.0, compose.yaml checked" "$T/tuloste" && grep -q "# v9.0.0" "$T/deplex/compose.yaml"'
tarkista "pull ja up" 'grep -q "docker compose pull" "$T/kutsut" && grep -q "docker compose up -d" "$T/kutsut"'
tarkista "tunniste ja osoite näytetään" 'grep -q "Setup token (asked on the first screen): Tunniste_123-abc" "$T/tuloste" && grep -q "http://localhost:$PORTTI/setup" "$T/tuloste"'
tarkista "salasana ei näy tulosteessa" '! grep -q "$PW1" "$T/tuloste"'
tarkista "8 prosessoria: Jellyfinin raja oletus" '! grep -q DEPLEX_JELLYFIN_CPUS "$T/deplex/.env"'
tarkista "varoitus porttiohjauksesta näytetään" 'grep -q "Never forward its port to the internet" "$T/tuloste"'
tarkista "oletustaso koti, kuuntelee kaikkia (0.0.0.0)" '[ "$(env_arvo DEPLEX_ACCESS)" = home ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ]'
tarkista "kotitason loppuohje ja ohjelinkki" 'grep -q "Never forward port $PORTTI to the internet" "$T/tuloste" && grep -q "docs/remote-access.md" "$T/tuloste"'

echo "T2. Uudelleenajo samalla versiolla"
aja --version v9.0.0
tarkista "valmistuu ilman kysymyksiä" '[ "$(koodi)" = 0 ] && grep -q "already installed" "$T/tuloste"'
tarkista "salasana säilyy" '[ "$(env_arvo POSTGRES_PASSWORD)" = "$PW1" ]'

echo "T3. Päivitys"
aja --version v9.1.0 --yes
tarkista "valmistuu" '[ "$(koodi)" = 0 ] && grep -q "Updating .* from 9.0.0 to 9.1.0" "$T/tuloste"'
tarkista "versio vaihtui" '[ "$(env_arvo DEPLEX_VERSION)" = 9.1.0 ]'
tarkista "salasana ja media säilyvät" '[ "$(env_arvo POSTGRES_PASSWORD)" = "$PW1" ] && [ -n "$(env_arvo DEPLEX_MEDIA_PATH)" ]'
tarkista "uusi compose, vanha talteen" 'grep -q "# v9.1.0" "$T/deplex/compose.yaml" && grep -q "# v9.0.0" "$T/deplex/compose.yaml.previous"'
tarkista "DEPLEX_VERSION vain kerran" '[ "$(grep -c "^DEPLEX_VERSION=" "$T/deplex/.env")" = 1 ]'

echo "T4. Väärä tarkistussumma"
cp "$T/deplex/.env" "$T/env.ennen"; cp "$T/deplex/compose.yaml" "$T/compose.ennen"; : > "$T/kutsut"
aja --version v9.2.0 --yes
tarkista "keskeytyy" '[ "$(koodi)" != 0 ] && grep -q "does not match SHA256SUMS" "$T/tuloste"'
tarkista "mitään ei muutettu eikä käynnistetty" 'cmp -s "$T/env.ennen" "$T/deplex/.env" && cmp -s "$T/compose.ennen" "$T/deplex/compose.yaml" && ! grep -q "compose up" "$T/kutsut"'

echo "T5. Docker"
if [ "$KIELI" = sh ]; then
mv "$T/bin/docker" "$T/docker.tallessa"
PATH="$T/bin:/usr/bin:/bin" DEPLEX_RELEASES_URL="file://$T/julkaisu" sh "$ASENNA" --dir "$T/x" --yes > "$T/tuloste" 2>&1 && echo 0 > "$T/koodi" || echo 1 > "$T/koodi"
if command -v docker >/dev/null 2>&1 && [ "$(command -v docker)" != "$T/bin/docker" ]; then ok "Docker puuttuu (ohitettu: koneella on oikea Docker)"; else
tarkista "Docker puuttuu → asennusohje" '[ "$(koodi)" = 1 ] && grep -q "Docker is not installed" "$T/tuloste"'; fi
mv "$T/docker.tallessa" "$T/bin/docker"
fi
EI_AJOSSA=1 aja --version v9.0.0 --yes
tarkista "Docker ei käynnissä" '[ "$(koodi)" != 0 ] && grep -q "Docker is not running" "$T/tuloste"'
EI_COMPOSEA=1 aja --version v9.0.0 --yes
tarkista "Compose puuttuu" '[ "$(koodi)" != 0 ] && grep -q "Docker Compose v2 is missing" "$T/tuloste"'

echo "T6. Mediakansio"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes
tarkista "--yes ilman --mediaa" '[ "$(koodi)" != 0 ] && grep -q "no media folder given" "$T/tuloste"'
aja --version v9.0.0 --yes --media "$T/ei-ole"
tarkista "puuttuva kansio" '[ "$(koodi)" != 0 ] && grep -q "media folder does not exist" "$T/tuloste"'

echo "T7. Käyttöönotto jo tehty"
TILA=valmis aja --version v9.0.0 --yes --media "$T/media"
tarkista "ei tunnistetta, osoite kerrotaan" '[ "$(koodi)" = 0 ] && grep -q "setup was already done" "$T/tuloste" && ! grep -q "Setup token (asked" "$T/tuloste"'

echo "T9. Kahden prosessorin kone"
rm -rf "$T/deplex"
NCPU=2 aja --version v9.0.0 --yes --media "$T/media"
tarkista "Jellyfinin raja 2.0 (Docker hylkäisi 4.0)" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_JELLYFIN_CPUS)" = 2.0 ]'

echo "T8. Toisen kansion Deplex"
rm -rf "$T/deplex"
VIERAS=/srv/toinen aja --version v9.0.0 --yes --media "$T/media"
tarkista "keskeytyy ja neuvoo" '[ "$(koodi)" != 0 ] && grep -q "from /srv/toinen already runs here" "$T/tuloste" && [ ! -f "$T/deplex/.env" ]'

echo "T10. Käyttötasot"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access domain
tarkista "verkkotunnus: kuuntelee vain tätä konetta" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_ACCESS)" = domain ] && [ "$(env_arvo DEPLEX_BIND)" = 127.0.0.1 ]'
tarkista "verkkotunnus: käänteisvälityspalvelimen ohje" 'grep -q "Point your reverse proxy at http://127.0.0.1:$PORTTI" "$T/tuloste" && grep -q "#your-own-reverse-proxy" "$T/tuloste"'
tarkista "verkkotunnus: ei VPN-verkkoa" '! grep -q DEPLEX_HOME_NETWORKS "$T/deplex/.env"'
aja --version v9.0.0 --access home
tarkista "päivitys --accessilla vaihtaa tason" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_ACCESS)" = home ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ] && [ "$(grep -c "^DEPLEX_BIND=" "$T/deplex/.env")" = 1 ]'
aja --version v9.0.0
tarkista "päivitys ilman --accessia säilyttää tason" '[ "$(env_arvo DEPLEX_ACCESS)" = home ] && grep -q "Never forward port" "$T/tuloste"'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access vpn
tarkista "VPN: oletusverkko kodiksi" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_ACCESS)" = vpn ] && [ "$(env_arvo DEPLEX_HOME_NETWORKS)" = 100.64.0.0/10 ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ]'
tarkista "VPN: loppuohje" 'grep -q "On your VPN" "$T/tuloste" && grep -q "#level-2-vpn" "$T/tuloste"'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access vpn --vpn-network 10.8.0.0/24
tarkista "VPN: oma verkko" '[ "$(env_arvo DEPLEX_HOME_NETWORKS)" = 10.8.0.0/24 ]'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access kaikille
tarkista "tuntematon taso hylätään" '[ "$(koodi)" != 0 ] && grep -q "home, vpn or domain" "$T/tuloste" && [ ! -f "$T/deplex/.env" ]'
aja --version v9.0.0 --yes --media "$T/media" --access domain --bind 0.0.0.0
tarkista "--bind ohittaa tason oletuksen" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ]'
echo "T11. Oma verkkotunnus: valmis reuna, oma Traefik, muu välityspalvelin (0.8.0)"
export DEPLEX_EDGE_WAIT=0
tarkista "varmenteen tarkistus kysyy osoitetta, joka on olemassa (0.42.2)" 'for f in install.sh install.ps1; do grep -q "omain/healthz" "$JUURI/deploy/$f" || grep -q "OMAIN/healthz" "$JUURI/deploy/$f" || exit 1; done; grep -q "\"/healthz\"" "$JUURI/crates/core-api/src/main.rs"'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access domain --proxy edge --domain media.example.org --email minä@example.org
tarkista "valmis reuna: asetukset" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_PROXY)" = edge ] && [ "$(env_arvo DEPLEX_HOST)" = media.example.org ] && [ "$(env_arvo DEPLEX_PUBLIC_URL)" = https://media.example.org ] && [ "$(env_arvo DEPLEX_EDGE_EMAIL)" = minä@example.org ]'
tarkista "valmis reuna: kaksi eri satunnaista avainta" 'a=$(env_arvo DEPLEX_EDGE_BOUNCER_KEY); b=$(env_arvo DEPLEX_EDGE_READ_KEY); [ ${#a} -ge 40 ] && [ ${#b} -ge 40 ] && [ "$a" != "$b" ]'
tarkista "valmis reuna: lisätiedosto käyttöön ja tarkistettuna paikalleen" '[ "$(env_arvo COMPOSE_FILE)" = "compose.yaml$EROTIN""compose.edge.yaml" ] && cmp -s "$T/deplex/compose.edge.yaml" "$T/julkaisu/download/v9.0.0/compose.edge.yaml"'
tarkista "valmis reuna kotona: kotiverkko säilyy (0.0.0.0)" '[ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ] && [ "$(env_arvo DEPLEX_ACCESS)" = domain ]'
tarkista "valmis reuna: loppuohje porteista ja DNS:stä" 'grep -q "forwards ports 80 and 443" "$T/tuloste" && grep -q "A record" "$T/tuloste"'
a1=$(env_arvo DEPLEX_EDGE_BOUNCER_KEY)
aja --version v9.1.0 --yes
tarkista "päivitys säilyttää reunan ja avaimet, uusi lisätiedosto" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_EDGE_BOUNCER_KEY)" = "$a1" ] && [ "$(env_arvo DEPLEX_PROXY)" = edge ] && [ -f "$T/deplex/compose.edge.yaml" ]'
aja --version v9.1.0 --yes --proxy edge --domain toinen.example.org --email -
tarkista "--proxy päivityksessä vaihtaa verkkotunnuksen, avaimet säilyvät" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_HOST)" = toinen.example.org ] && [ "$(env_arvo DEPLEX_EDGE_BOUNCER_KEY)" = "$a1" ] && [ "$(grep -c "^DEPLEX_HOST=" "$T/deplex/.env")" = 1 ]'
aja --version v9.1.0 --yes --proxy edge --domain toinen.example.org --email - --edge-behind 192.168.1.1
tarkista "toisen välityspalvelimen takana (0.42.1): luotettu osoite, varmenne portista 443, loppuohje" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_EDGE_PROXY_PROTOCOL)" = 192.168.1.1 ] && [ "$(env_arvo DEPLEX_EDGE_CHALLENGE)" = tlschallenge=true ] && grep -q "the proxy at 192.168.1.1 passes toinen.example.org" "$T/tuloste" && ! grep -q "forwards ports 80 and 443" "$T/tuloste"'
tarkista "oma osoite näkyy käyttöönoton ohjeessa (0.42.2)" 'grep -q "Finish the setup" "$T/tuloste" && grep -q "https://toinen.example.org/setup" "$T/tuloste"'
aja --version v9.1.0 --yes
tarkista "päivitys säilyttää sen" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_EDGE_PROXY_PROTOCOL)" = 192.168.1.1 ] && [ "$(env_arvo DEPLEX_EDGE_CHALLENGE)" = tlschallenge=true ]'
aja --version v9.1.0 --yes --proxy edge --domain toinen.example.org --email - --edge-behind none
tarkista "--edge-behind none palauttaa oletuksen" '[ "$(koodi)" = 0 ] && [ -z "$(env_arvo DEPLEX_EDGE_PROXY_PROTOCOL)" ] && [ -z "$(env_arvo DEPLEX_EDGE_CHALLENGE)" ]'
aja --version v9.1.0 --yes --proxy edge --domain toinen.example.org --edge-behind reititin
tarkista "--edge-behind: muu kuin osoite hylätään" '[ "$(koodi)" != 0 ] && grep -qi "IPv4 address" "$T/tuloste"'
aja --version v9.1.0 --yes --proxy other --domain toinen.example.org --edge-behind 192.168.1.1
tarkista "--edge-behind vain valmiin reunan kanssa" '[ "$(koodi)" != 0 ]'
aja --version v9.1.0 --yes --access home
tarkista "kotitasolle palatessa reunan lisätiedosto pois, orvot kontit poistetaan" '[ "$(koodi)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ] && [ -z "$(env_arvo DEPLEX_PROXY)" ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ] && grep -q "compose up -d --remove-orphans" "$T/kutsut"'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access domain --proxy traefik --domain media.example.org --traefik-network verkko
tarkista "oma Traefik: asetukset ja lisätiedosto" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_TRAEFIK_NETWORK)" = verkko ] && [ "$(env_arvo COMPOSE_FILE)" = "compose.yaml$EROTIN""compose.traefik.yaml" ] && [ -f "$T/deplex/compose.traefik.yaml" ] && [ "$(env_arvo DEPLEX_BIND)" = 127.0.0.1 ]'
rm -rf "$T/deplex"
EI_VERKKOA=1 aja --version v9.0.0 --yes --media "$T/media" --access domain --proxy traefik --domain media.example.org
tarkista "oma Traefik: puuttuva verkko pysäyttää ennen asetuksia" '[ "$(koodi)" != 0 ] && grep -qiE "traefik-?network" "$T/tuloste" && [ ! -f "$T/deplex/.env" ]'
aja --version v9.0.0 --yes --media "$T/media" --access domain --proxy other --domain media.example.org
tarkista "muu välityspalvelin: vain tämä kone, ei lisätiedostoa" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_BIND)" = 127.0.0.1 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ] && grep -q "Point your reverse proxy" "$T/tuloste"'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access domain --proxy edge
tarkista "verkkotunnus vaaditaan" '[ "$(koodi)" != 0 ] && grep -qi "domain" "$T/tuloste" && [ ! -f "$T/deplex/.env" ]'
aja --version v9.0.0 --yes --media "$T/media" --access vpn --proxy edge --domain media.example.org
tarkista "--proxy vain verkkotunnustasolla" '[ "$(koodi)" != 0 ] && [ ! -f "$T/deplex/.env" ]'
aja --version v9.0.0 --yes --media "$T/media" --proxy edge --domain "media example"
tarkista "virheellinen verkkotunnus hylätään" '[ "$(koodi)" != 0 ] && [ ! -f "$T/deplex/.env" ]'
unset DEPLEX_EDGE_WAIT

if [ "$KIELI" = sh ] && [ "$(uname -s)" = Linux ]; then
  rm -rf "$T/deplex"
  JULKINEN_IP=203.0.113.7 aja --version v9.0.0 --yes --media "$T/media"
  tarkista "julkinen osoite: varoitus ja turvallinen oletus" '[ "$(koodi)" = 0 ] && grep -q "public internet address (203.0.113.7)" "$T/tuloste" && [ "$(env_arvo DEPLEX_ACCESS)" = domain ] && [ "$(env_arvo DEPLEX_BIND)" = 127.0.0.1 ]'
  tarkista "VPN- ja kotiosoitteet eivät ole julkisia" '! grep -q "100.101.5.6)" "$T/tuloste"'
fi

echo "T12. Lisälevyt (0.9.0)"
rm -rf "$T/deplex"; mkdir -p "$T/levy2" "$T/levy3" "$T/levy4" "$T/levy5"
aja --version v9.0.0 --yes --media "$T/media" --media-extra "$T/levy2"
tarkista "ensiasennus: lisälevy paikkaan 2" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_MEDIA_PATH_2)" = "$(cd "$T/levy2" && pwd)" ] && grep -q "seen as /media2" "$T/tuloste"'
aja --version v9.1.0 --yes --media-extra "$T/levy3,$T/levy2"
tarkista "päivitys: uusi seuraavaan paikkaan, sama ei kahdesti" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_MEDIA_PATH_3)" = "$(cd "$T/levy3" && pwd)" ] && [ "$(grep -c "levy2" "$T/deplex/.env")" = 1 ]'
aja --version v9.1.0 --yes --media-extra "$T/levy4,$T/levy5"
tarkista "neljäs lisälevy ei mahdu" '[ "$(koodi)" != 0 ] && grep -q "at most three extra media folders" "$T/tuloste" && [ "$(env_arvo DEPLEX_MEDIA_PATH_4)" = "$(cd "$T/levy4" && pwd)" ]'
aja --version v9.1.0 --yes --media-extra "$T/ei-ole"
tarkista "puuttuva lisälevy: selkeä virhe" '[ "$(koodi)" != 0 ] && grep -q "extra media folder does not exist" "$T/tuloste"'
tarkista "compose liittää lisälevyt vain luku -tilassa" 'grep -q "DEPLEX_MEDIA_PATH_2:-deplex-media-2}:/media2:ro" "$T/deplex/compose.yaml"'

echo "T13. Aiemman asennuksen levyt (0.10.1)"
rm -rf "$T/deplex"
VANHA_LEVY=1 aja --version v9.0.0 --yes --media "$T/media"
tarkista "ensiasennus pysähtyy ja neuvoo" '[ "$(koodi)" != 0 ] && grep -q "An earlier Deplex installation left its data" "$T/tuloste" && grep -q "com.docker.compose.project=deplex" "$T/tuloste" && [ ! -e "$T/deplex" ]'
aja --version v9.0.0 --yes --media "$T/media"
tarkista "ilman vanhaa levyä asennus onnistuu" '[ "$(koodi)" = 0 ]'
VANHA_LEVY=1 aja --version v9.1.0 --yes
tarkista "päivitys omassa kansiossa ei pysähdy levyyn" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_VERSION)" = 9.1.0 ]'

echo "T14. Lähiverkko-osoite (0.10.1)"
if [ "$KIELI" = sh ] && [ "$(uname -s)" = Linux ]; then
  rm -rf "$T/deplex"
  aja --version v9.0.0 --yes --media "$T/media"
  tarkista "koti: DEPLEX_LAN_URL koneen osoitteesta" '[ "$(env_arvo DEPLEX_LAN_URL)" = "http://192.168.1.20:$PORTTI" ]'
  tarkista "koti: loppuohjeessa oikea osoite" 'grep -q "Other devices at home: http://192.168.1.20:$PORTTI" "$T/tuloste"'
  aja --version v9.0.0
  tarkista "uudelleenajo: osoite kerran" '[ "$(grep -c "^DEPLEX_LAN_URL=" "$T/deplex/.env")" = 1 ]'
  rm -rf "$T/deplex"
  aja --version v9.0.0 --yes --media "$T/media" --access vpn
  tarkista "VPN: kotiosoite loppuohjeessa" 'grep -q "At home: http://192.168.1.20:$PORTTI" "$T/tuloste"'
  rm -rf "$T/deplex"
  aja --version v9.0.0 --yes --media "$T/media" --access domain
  tarkista "verkkotunnus: ei lähiverkko-osoitetta" '[ -z "$(env_arvo DEPLEX_LAN_URL)" ]'
else
  rm -rf "$T/deplex"
  aja --version v9.0.0 --yes --media "$T/media"
  tarkista "ilman tunnistettavaa osoitetta: paikkamerkki loppuohjeessa" '[ "$(koodi)" = 0 ] && grep -q "this computer.s IP" "$T/tuloste"'
fi

echo "T15. Radiopaja (0.15.0): muistutus ja kolme erikseen valittavaa osaa"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media"
tarkista "oletus: ei Radiopajaa" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_RADIO)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ] && [ ! -e "$T/deplex/compose.radio.yaml" ]'
aja --version v9.0.0 --yes --radio on
K=$(env_arvo DEPLEX_RADIO_KEY)
tarkista "päälle: avain, nauhoitin oletuksena pois, live ja podcastit päälle, overlay" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_RADIO)" = 1 ] && [ ${#K} -ge 32 ] && [ "$(env_arvo DEPLEX_RADIO_RECORDING)" = 0 ] && [ "$(env_arvo DEPLEX_RADIO_LIVE)" = 1 ] && [ "$(env_arvo DEPLEX_RADIO_PODCASTS)" = 1 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml:compose.radio.yaml ] && [ -f "$T/deplex/compose.radio.yaml" ]'
tarkista "muistutus näytetään ennen osien valintaa" 'grep -q "check the laws and regulations" "$T/tuloste" && grep -q "You are responsible for how you use your own Deplex server" "$T/tuloste" && grep -q "Choose each part separately" "$T/tuloste"'
tarkista "yhteenveto valituista osista" 'grep -q "Radiopaja: on — live radio, podcasts" "$T/tuloste"'
aja --version v9.0.0 --yes --radio-recording on
tarkista "nauhoitin päälle: muistutus, avain säilyy" '[ "$(env_arvo DEPLEX_RADIO_RECORDING)" = 1 ] && [ "$(env_arvo DEPLEX_RADIO_KEY)" = "$K" ] && grep -q "check the laws and regulations" "$T/tuloste" && grep -q "song recorder, live radio, podcasts" "$T/tuloste"'
aja --version v9.0.0 --yes --radio-live off --radio-podcasts off
tarkista "live ja podcastit pois, nauhoitin jää" '[ "$(env_arvo DEPLEX_RADIO_LIVE)" = 0 ] && [ "$(env_arvo DEPLEX_RADIO_PODCASTS)" = 0 ] && [ "$(env_arvo DEPLEX_RADIO)" = 1 ] && grep -q "Radiopaja: on — song recorder (change" "$T/tuloste"'
aja --version v9.0.0 --yes --radio-recording off
tarkista "ei yhtään osaa: Radiopaja pois" '[ "$(env_arvo DEPLEX_RADIO)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ] && grep -q "no part chosen" "$T/tuloste"'
aja --version v9.0.0 --yes --radio on --radio-live on
tarkista "uudelleen päälle samalla avaimella" '[ "$(env_arvo DEPLEX_RADIO)" = 1 ] && [ "$(env_arvo DEPLEX_RADIO_KEY)" = "$K" ] && [ "$(env_arvo DEPLEX_RADIO_LIVE)" = 1 ]'
aja --version v9.0.0 --yes --radio off
tarkista "pois: overlay pois COMPOSE_FILEsta" '[ "$(env_arvo DEPLEX_RADIO)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ]'
aja --version v9.0.0 --yes --radio-live maybe
tarkista "väärä arvo: selkeä virhe" '[ "$(koodi)" != 0 ] && grep -qi "radio-\?live is on or off\|radiolive is on or off" "$T/tuloste"'

echo "T21. Tekoäly (0.38.0): ei koskaan itsestään, --ai on|off"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media"
tarkista "ensiasennus: kerrotaan ja kysytään, oletus ei" '[ "$(koodi)" = 0 ] && grep -q "AI search by meaning (optional)" "$T/tuloste" && [ "$(env_arvo DEPLEX_AI)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ] && [ ! -e "$T/deplex/compose.ai.yaml" ] && grep -q "AI search: not added (add later" "$T/tuloste"'
sed -i '/^DEPLEX_AI=/d' "$T/deplex/.env"
aja --version v9.1.0 --yes
tarkista "vanhan asennuksen päivitys: ei kysymystä, ei tekoälyä" '[ "$(koodi)" = 0 ] && ! grep -q "AI search by meaning (optional)" "$T/tuloste" && [ "$(env_arvo DEPLEX_AI)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ]'
aja --version v9.0.0 --yes --ai on
tarkista "--ai on: lisätiedosto julkaisusta" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_AI)" = 1 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.ai.yaml ] && head -1 "$T/deplex/compose.ai.yaml" | grep -q "# v9.0.0" && grep -q "AI search: added" "$T/tuloste"'
aja --version v9.1.0 --yes
tarkista "päivitys säilyttää tekoälyn ja päivittää lisätiedoston" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_AI)" = 1 ] && head -1 "$T/deplex/compose.ai.yaml" | grep -q "# v9.1.0"'
: > "$T/kutsut"
aja --version v9.1.0 --yes --ai off
tarkista "--ai off: lisätiedosto pois, malli poistetaan" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_AI)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml ] && grep -q "volume rm deplex_deplex-ai-models" "$T/kutsut" && grep -q "AI search removed" "$T/tuloste" && grep -q "compose up -d --remove-orphans" "$T/kutsut"'
: > "$T/kutsut"
aja --version v9.1.0 --yes --ai off
tarkista "toinen --ai off: ei poistoa uudelleen" '! grep -q "volume rm deplex_deplex-ai-models" "$T/kutsut"'
aja --version v9.1.0 --yes --ai maybe
tarkista "väärä arvo: selkeä virhe" '[ "$(koodi)" != 0 ] && grep -qi "ai is on or off" "$T/tuloste"'

echo "T16. Lisäosat jälkikäteen (0.16.0)"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media"
aja --version v9.0.0 --yes --add-overlay nvidia
tarkista "lisäys: COMPOSE_FILE ja tiedosto julkaisusta" '[ "$(koodi)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.nvidia.yaml ] && head -1 "$T/deplex/compose.nvidia.yaml" | grep -q "# v9.0.0" && grep -q "Optional parts: nvidia" "$T/tuloste"'
tarkista "lisäys tarkistetaan ennen käynnistystä (compose config)" 'grep -q "docker compose config -q" "$T/kutsut"'
aja --version v9.0.0 --yes --radio on
tarkista "Radiopajan päälle kytkentä säilyttää lisäosan" '[ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.radio.yaml${EROTIN}compose.nvidia.yaml ]'
aja --version v9.1.0 --yes
tarkista "päivitys säilyttää lisäosat ja päivittää niiden tiedostot" '[ "$(koodi)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.radio.yaml${EROTIN}compose.nvidia.yaml ] && head -1 "$T/deplex/compose.nvidia.yaml" | grep -q "# v9.1.0" && head -1 "$T/deplex/compose.radio.yaml" | grep -q "# v9.1.0"'
sed -i "s/^COMPOSE_FILE=.*/&${EROTIN}compose.livetv.yaml${EROTIN}compose.oma.yaml/" "$T/deplex/.env"
echo "services: {}" > "$T/deplex/compose.oma.yaml"
aja --version v9.1.0 --yes --radio off
tarkista "käsin lisätyt säilyvät, oma tiedosto ennallaan" '[ "$(koodi)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.nvidia.yaml${EROTIN}compose.livetv.yaml${EROTIN}compose.oma.yaml ] && [ -f "$T/deplex/compose.livetv.yaml" ] && [ "$(cat "$T/deplex/compose.oma.yaml")" = "services: {}" ] && grep -q "Kept your own compose.oma.yaml" "$T/tuloste"'
aja --version v9.1.0 --yes --remove-overlay nvidia,compose.livetv.yaml
tarkista "poisto" '[ "$(koodi)" = 0 ] && [ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.oma.yaml ]'
aja --version v9.1.0 --yes --add-overlay sonarr
tarkista "sonarr tuo arr-sillan mukanaan" '[ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.oma.yaml${EROTIN}compose.arr.yaml${EROTIN}compose.sonarr.yaml ]'
ENNEN=$(env_arvo COMPOSE_FILE)
CONFIG_VIRHE=1 aja --version v9.1.0 --yes --add-overlay livetv-teksti
tarkista "asetusta vaativa lisäys: virhe, COMPOSE_FILE ennallaan, ei käynnistystä" '[ "$(koodi)" != 0 ] && [ "$(env_arvo COMPOSE_FILE)" = "$ENNEN" ] && grep -q "need settings first" "$T/tuloste" && ! tail -1 "$T/kutsut" | grep -q "compose up"'
aja --version v9.1.0 --yes --add-overlay gpu
tarkista "tuntematon nimi: selkeä virhe" '[ "$(koodi)" != 0 ] && grep -qi "overlay is one of" "$T/tuloste"'
aja --version v9.1.0 --yes --access domain --proxy edge --domain media.esimerkki.fi
tarkista "välityspalvelimen vaihto säilyttää lisäosat" '[ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.edge.yaml${EROTIN}compose.oma.yaml${EROTIN}compose.arr.yaml${EROTIN}compose.sonarr.yaml ]'
aja --version v9.1.0 --yes --access home
tarkista "tasolta 3 poistuminen säilyttää lisäosat" '[ "$(env_arvo COMPOSE_FILE)" = compose.yaml${EROTIN}compose.oma.yaml${EROTIN}compose.arr.yaml${EROTIN}compose.sonarr.yaml ]'

echo "T17. Päivitys: varmuuskopio ja asennustieto (0.18.0)"
rm -rf "$T/deplex"
: > "$T/kutsut"
aja --version v9.0.0 --yes --media "$T/media"
TAPA=sh; [ "$KIELI" = ps ] && TAPA=ps1
tarkista "asennustapa ja kansio .envissä" '[ "$(env_arvo DEPLEX_INSTALL_METHOD)" = "$TAPA" ] && [ "$(env_arvo DEPLEX_INSTALL_DIR)" = "$(cd "$T/deplex" && pwd)" ]'
tarkista "ensiasennus: ei varmuuskopiota" '[ ! -d "$T/deplex/backups" ] && ! grep -q pg_dump "$T/kutsut"'
aja --version v9.0.0 --yes
tarkista "sama versio: ei varmuuskopiota" '[ ! -d "$T/deplex/backups" ]'
mkdir -p "$T/deplex/backups"
for i in 1 2 3 4 5 6; do echo vanha > "$T/deplex/backups/deplex-db-v8.0.$i-20260101-00000$i.dump"; touch -d "2026-01-0$i" "$T/deplex/backups/deplex-db-v8.0.$i-20260101-00000$i.dump"; done
: > "$T/kutsut"
aja --version v9.1.0 --yes
UUSI=$(ls "$T/deplex/backups" | grep "^deplex-db-9.0.0-" | head -1)
tarkista "päivitys: varmuuskopio ennen version vaihtoa (pg_dump, kopio, siivous)" '[ "$(koodi)" = 0 ] && [ -n "$UUSI" ] && [ "$(cat "$T/deplex/backups/$UUSI")" = PGDMP-testi ] && grep -q "pg_dump -U deplex -Fc" "$T/kutsut" && grep -q "compose cp deplex-db:/tmp/deplex-backup.dump" "$T/kutsut" && [ "$(env_arvo DEPLEX_VERSION)" = 9.1.0 ]'
tarkista "varmuuskopio ennen käynnistystä" '[ "$(grep -n "pg_dump" "$T/kutsut" | head -1 | cut -d: -f1)" -lt "$(grep -n "compose up -d --remove-orphans" "$T/kutsut" | head -1 | cut -d: -f1)" ]'
tarkista "viisi uusinta säilyy" '[ "$(ls "$T/deplex/backups" | wc -l)" = 5 ] && [ -f "$T/deplex/backups/$UUSI" ] && [ ! -f "$T/deplex/backups/deplex-db-v8.0.1-20260101-000001.dump" ] && [ ! -f "$T/deplex/backups/deplex-db-v8.0.2-20260101-000002.dump" ]'
[ "$KIELI" = ps ] || tarkista "varmuuskopion oikeudet 600" '[ "$(stat -c %a "$T/deplex/backups/$UUSI")" = 600 ]'
VARMISTUS_VIRHE=1 aja --version v9.0.0 --yes
tarkista "epäonnistunut varmuuskopio: virhe, versio ennallaan" '[ "$(koodi)" != 0 ] && grep -q "backup failed" "$T/tuloste" && [ "$(env_arvo DEPLEX_VERSION)" = 9.1.0 ]'
VARMISTUS_VIRHE=1 aja --version v9.0.0 --yes --no-backup
tarkista "--no-backup ohittaa" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_VERSION)" = 9.0.0 ] && grep -q "No database backup" "$T/tuloste"'
: > "$T/kutsut"
KANTA_SEIS=1 aja --version v9.1.0 --yes
tarkista "sammunut kanta käynnistetään varmuuskopiota varten" '[ "$(koodi)" = 0 ] && grep -q "compose up -d deplex-db" "$T/kutsut" && ls "$T/deplex/backups" | grep -q "^deplex-db-9.0.0-"'
mv "$T/julkaisu/download/v9.1.0/compose.intel.yaml" "$T/intel.tallessa"
grep -v "compose.intel.yaml" "$T/julkaisu/download/v9.1.0/SHA256SUMS" > "$T/s" && cp "$T/julkaisu/download/v9.1.0/SHA256SUMS" "$T/sums.tallessa" && mv "$T/s" "$T/julkaisu/download/v9.1.0/SHA256SUMS"
ENNEN=$(env_arvo COMPOSE_FILE)
aja --version v9.1.0 --yes --add-overlay intel
tarkista "puuttuva lisätiedosto: virhe ja COMPOSE_FILE ennallaan" '[ "$(koodi)" != 0 ] && grep -q "no such file" "$T/tuloste" && [ "$(env_arvo COMPOSE_FILE)" = "$ENNEN" ]'
mv "$T/intel.tallessa" "$T/julkaisu/download/v9.1.0/compose.intel.yaml"; mv "$T/sums.tallessa" "$T/julkaisu/download/v9.1.0/SHA256SUMS"
aja --version v9.1.0 --yes
tarkista "seuraava ajo toimii" '[ "$(koodi)" = 0 ]'

echo "T19. Oma välityspalvelin: luotettu osoite, kotiverkot ja Caddy-esimerkki (0.21.1)"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --access domain --proxy other --domain media.koti.example --home-network 192.168.1.0/24,100.64.0.0/10
tarkista "samalla koneella: gateway, vain 127.0.0.1" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_PROXY_HOST)" = gateway ] && [ "$(env_arvo DEPLEX_BIND)" = 127.0.0.1 ] && [ "$(env_arvo DEPLEX_PUBLIC_URL)" = https://media.koti.example ]'
tarkista "kotiverkot myös verkkotunnustasolla" '[ "$(env_arvo DEPLEX_HOME_NETWORKS)" = 192.168.1.0/24,100.64.0.0/10 ]'
tarkista "loppuohjeessa Caddy-esimerkki" 'grep -q "media.koti.example {" "$T/tuloste" && grep -q "reverse_proxy 127.0.0.1:$PORTTI" "$T/tuloste" && grep -q "header_up X-Real-Ip {client_ip}" "$T/tuloste"'
aja --version v9.1.0 --yes
tarkista "päivitys säilyttää luotetun välityspalvelimen" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_PROXY_HOST)" = gateway ] && [ "$(grep -c "^DEPLEX_PROXY_HOST=" "$T/deplex/.env")" = 1 ]'
aja --version v9.1.0 --yes --proxy-host 192.168.1.5
tarkista "toisella koneella: osoite, kuuntelee verkkoa, palomuurimuistutus" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_PROXY_HOST)" = 192.168.1.5 ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ] && [ "$(env_arvo DEPLEX_PROXY)" = other ] && grep -q "Let only 192.168.1.5 reach" "$T/tuloste"'
aja --version v9.1.0 --yes --access home
tarkista "kotitasolle palatessa luotettu välityspalvelin pois" '[ "$(koodi)" = 0 ] && [ -z "$(env_arvo DEPLEX_PROXY_HOST)" ] && [ -z "$(env_arvo DEPLEX_PROXY)" ]'
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media" --proxy other --proxy-host gateway --bind 0.0.0.0
# PowerShellin virheilmoitus rivittyy konsolin leveyteen ("     | " jatkoriveillä, CI): yhdeksi riviksi ennen hakua.
# Värikoodit, rivinvaihdot, jatkorivien | ja välilyönnit pois, jolloin rivitys ei haittaa edes sanan keskellä.
yksirivi() { sed 's/\x1b\[[0-9;]*m//g' "$T/tuloste" | tr -d ' \n|'; }
tarkista "gateway ja verkkoon kuuntelu hylätään" '[ "$(koodi)" != 0 ] && yksirivi | grep -q "listenson127.0.0.1" && [ ! -f "$T/deplex/.env" ]'
aja --version v9.0.0 --yes --media "$T/media" --proxy edge --proxy-host gateway --domain media.example.org
tarkista "--proxy-host vain muun välityspalvelimen kanssa" '[ "$(koodi)" != 0 ] && [ ! -f "$T/deplex/.env" ]'
aja --version v9.0.0 --yes --media "$T/media" --proxy-host jossain
tarkista "virheellinen --proxy-host hylätään" '[ "$(koodi)" != 0 ] && [ ! -f "$T/deplex/.env" ]'
export DEPLEX_EDGE_WAIT=0
aja --version v9.0.0 --yes --media "$T/media" --proxy edge --domain media.example.org --email -
tarkista "valmis reuna ei kirjoita omaa luotettua osoitetta" '[ "$(koodi)" = 0 ] && [ -z "$(env_arvo DEPLEX_PROXY_HOST)" ]'
unset DEPLEX_EDGE_WAIT

echo "T20. Kotitasolta omaan välityspalvelimeen jälkikäteen (0.21.2)"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media"
PW1=$(env_arvo POSTGRES_PASSWORD)
# Lähiverkko-osoite kirjoitetaan vain, kun koneen osoite löytyy (T14 ajetaan vain Linuxin sh:lla).
tarkista "lähtötilanne: kotitaso, kuuntelee verkkoa" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_ACCESS)" = home ] && [ "$(env_arvo DEPLEX_BIND)" = 0.0.0.0 ]'
aja --version v9.1.0 --yes --proxy other --domain deplex.koti.example --home-network 192.168.1.0/24,100.64.0.0/10
tarkista "vaihto: verkkotunnus, vain 127.0.0.1, luotettu välityspalvelin" '[ "$(koodi)" = 0 ] && [ "$(env_arvo DEPLEX_ACCESS)" = domain ] && [ "$(env_arvo DEPLEX_BIND)" = 127.0.0.1 ] && [ "$(env_arvo DEPLEX_PROXY)" = other ] && [ "$(env_arvo DEPLEX_PROXY_HOST)" = gateway ]'
tarkista "vaihto: osoite ja kotiverkot" '[ "$(env_arvo DEPLEX_PUBLIC_URL)" = https://deplex.koti.example ] && [ "$(env_arvo DEPLEX_HOME_NETWORKS)" = 192.168.1.0/24,100.64.0.0/10 ] && [ -z "$(env_arvo DEPLEX_LAN_URL)" ]'
tarkista "vaihto: tietokannan salasana ja mediakansio ennallaan" '[ "$(env_arvo POSTGRES_PASSWORD)" = "$PW1" ] && [ "$(env_arvo DEPLEX_MEDIA_PATH)" = "$T/media" ]'
tarkista "vaihto: Caddy-esimerkki" 'grep -q "deplex.koti.example {" "$T/tuloste" && grep -q "reverse_proxy 127.0.0.1:$PORTTI" "$T/tuloste"'

echo "T22. Tarkistus ilman muutoksia (0.42.0)"
rm -rf "$T/deplex"; : > "$T/kutsut"
aja --check --media "$T/media"
tarkista "valmis: koodi 0, media ja Docker OK" '[ "$(koodi)" = 0 ] && grep -q "^OK    Docker is running" "$T/tuloste" && grep -q "^OK    media folder: .* (1 subfolders)" "$T/tuloste" && grep -q "Ready. Nothing was changed" "$T/tuloste"'
tarkista "mitään ei muutettu eikä ladattu" '[ ! -e "$T/deplex" ] && ! grep -qE "compose (up|pull)|pull|run" "$T/kutsut"'
aja --check --media "$T/ei-ole"
tarkista "puuttuva mediakansio: FAIL ja virhekoodi" '[ "$(koodi)" != 0 ] && grep -q "^FAIL  media folder does not exist" "$T/tuloste" && [ ! -e "$T/deplex" ]'
VANHA_LEVY=1 aja --check --media "$T/media"
tarkista "aiemman asennuksen tiedot: FAIL" '[ "$(koodi)" != 0 ] && grep -q "^FAIL  data of an earlier installation" "$T/tuloste"'
EI_AJOSSA=1 aja --check --media "$T/media"
tarkista "Docker ei käynnissä: FAIL" '[ "$(koodi)" != 0 ] && grep -q "^FAIL  Docker is not running" "$T/tuloste"'
EI_VERKKOA=1 aja --check --media "$T/media" --access domain --proxy traefik --domain media.example.org
tarkista "Traefikin verkko puuttuu: FAIL" '[ "$(koodi)" != 0 ] && grep -q "^FAIL  Docker network" "$T/tuloste"'
aja --version v9.0.0 --yes --media "$T/media"
ENNEN=$(cksum < "$T/deplex/.env")
aja --check
tarkista "asennettuna: kertoo version, .env ennallaan" '[ "$(koodi)" = 0 ] && grep -q "installed already: Deplex 9.0.0" "$T/tuloste" && [ "$(cksum < "$T/deplex/.env")" = "$ENNEN" ]'

echo "T23. deplex-doctor (0.42.0)"
printf 'DEPLEX_HOST=salainen.example.org\nDEPLEX_ROMM_TOKEN=romm-avain-9\n' >> "$T/deplex/.env"
mkdir -p "$T/tohtori"
cat > "$T/tohtori/docker" <<'EOF3'
#!/bin/sh
case "$*" in
  "logs --tail 3000 deplex") cat <<'L'
{"level":"INFO","fields":{"message":"ASENNUS KESKEN: Setup token: Tunniste_123-abc"}}
{"level":"WARN","fields":{"message":"ei auki","virhe":"/media/Elokuvat/Salainen Filmi (2020).mkv: Permission denied","profiili":"Aino Testi","api_key":"abc123xyz"}}
{"level":"ERROR","fields":{"message":"yhteys 192.168.1.77 https://koti.example.net/x?token=t0k3n aino@example.test Bearer abcdefgh12345678"}}
{"level":"WARN","fields":{"message":"Setup token: Tunniste_123-abc"}}
L
  ;;
  *label=com.docker.compose.project*) echo c1 ;;
  "inspect -f"*c1) echo "/deplex | ghcr.io/nrahkko/deplex:9.0.0 | running (healthy) | restarts 0 | exit 0" ;;
  *) echo ok ;;
esac
exit 0
EOF3
chmod +x "$T/tohtori/docker"
if [ "$KIELI" = ps ]; then PATH="$T/tohtori:$PATH" pwsh -NoProfile -NonInteractive -File "$JUURI/assistant/scripts/deplex-doctor.ps1" -Dir "$T/deplex" > "$T/tuloste" 2>&1; echo $? > "$T/koodi"
else PATH="$T/tohtori:$PATH" sh "$JUURI/assistant/scripts/deplex-doctor.sh" --dir "$T/deplex" > "$T/tuloste" 2>&1; echo $? > "$T/koodi"; fi
tarkista "raportti: versio, kontti, media ja virheet" '[ "$(koodi)" = 0 ] && grep -q "DEPLEX_VERSION: 9.0.0" "$T/tuloste" && grep -q "^deplex | ghcr.io" "$T/tuloste" && grep -q "media folder 1: ok, 1 subfolders" "$T/tuloste" && grep -q "Permission denied" "$T/tuloste"'
tarkista "ei salaisuuksia, nimiä, osoitteita eikä polkuja" '! grep -qE "$(env_arvo POSTGRES_PASSWORD)|romm-avain|salainen|Salainen|Aino|abc123xyz|t0k3n|192\.168|example|abcdefgh12345678|Tunniste_123" "$T/tuloste"'

if [ "$KIELI" = sh ]; then
echo "T18. Päivitys putken kautta (0.18.1)"
rm -rf "$T/deplex"
aja --version v9.0.0 --yes --media "$T/media"
: > "$T/kutsut"
# Kuten curl … | sh: skripti tulee vakiosyötteestä, ja docker compose exec (jäljitelmä) lukee sen, jos voi.
PUTKI=1 DEPLEX_RELEASES_URL="file://$T/julkaisu" sh -s -- --dir "$T/deplex" --port $PORTTI --no-browser --version v9.1.0 --yes < "$JUURI/deploy/install.sh" > "$T/tuloste" 2>&1; echo $? > "$T/koodi"
lopeta_palvelin
tarkista "päivitys menee loppuun: varmuuskopio, käynnistys ja asennustieto" '[ "$(koodi)" = 0 ] && grep -q "pg_dump" "$T/kutsut" && grep -q "compose up -d --remove-orphans" "$T/kutsut" && [ "$(env_arvo DEPLEX_INSTALL_METHOD)" = sh ] && grep -q "^Folder: " "$T/tuloste"'
tarkista "jokainen docker compose exec lukee tyhjästä" '! grep -n "docker compose exec" "$JUURI/deploy/install.sh" | grep -v "^[0-9]*: *#" | grep -v "</dev/null"'
fi

echo
if [ "$VIRHEET" = 0 ]; then echo "asentaja_testi ($KIELI): kaikki OK"; else echo "asentaja_testi ($KIELI): $VIRHEET virhettä"; cat "$T/tuloste"; exit 1; fi
