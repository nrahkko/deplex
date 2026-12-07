#!/bin/sh
# Käynnistää testi-OIDC:n, testi-Jellyfinin ja ytimen paikallisesti (vain kehitys).
# Käyttö: sh tools/testi/kaynnista.sh            kaikki alusta
#         sh tools/testi/kaynnista.sh vain-ydin  vain ydin uudelleen (testipalvelinten tila säilyy)
# Kirjastot voi vaihtaa ympäristömuuttujalla TESTI_KIRJASTOT (DEPLEX_JELLYFIN_LIBRARIES-muoto).
set -e
cd "$(dirname "$0")/../.."
LOKI=${LOKI:-/tmp/media-testi}
mkdir -p "$LOKI"
if [ "${1:-kaikki}" = vain-ydin ]; then
  [ -f "$LOKI/ydin.pid" ] && kill "$(cat "$LOKI/ydin.pid")" 2>/dev/null || true
  rm -f "$LOKI/ydin.pid"
  sleep 0.5
else
  for f in "$LOKI"/*.pid; do [ -f "$f" ] && kill "$(cat "$f")" 2>/dev/null || true; rm -f "$f"; done
  : > "$LOKI/ydin.log"
  sleep 0.5
  nohup python3 tools/testi/mock_oidc.py > "$LOKI/oidc.log" 2>&1 &
  echo $! > "$LOKI/oidc.pid"
  sh tools/testi/tee_suora_media.sh > /dev/null
  nohup python3 tools/testi/mock_jellyfin.py > "$LOKI/jellyfin.log" 2>&1 &
  echo $! > "$LOKI/jellyfin.pid"
  CAST_CERT_DIR="$LOKI/cast" nohup python3 tools/testi/mock_cast.py > "$LOKI/cast.log" 2>&1 &
  echo $! > "$LOKI/cast.pid"
  nohup python3 tools/testi/mock_seerr.py > "$LOKI/seerr.log" 2>&1 &
  echo $! > "$LOKI/seerr.pid"
  # beta.39: testi-OpenSubtitles (tekstitysten haku), portti 9900.
  nohup python3 tools/testi/mock_opensubtitles.py > "$LOKI/opensubtitles.log" 2>&1 &
  echo $! > "$LOKI/opensubtitles.pid"
  nohup python3 tools/testi/mock_matrix.py > "$LOKI/matrix.log" 2>&1 &
  echo $! > "$LOKI/matrix.pid"
  # beta.26: osoitepalvelu (sama allekirjoitus kuin deploy/osoite/osoite.py), testiavain.
  [ -s "$LOKI/osoite_avain" ] || python3 -c "import os; print(os.urandom(32).hex())" > "$LOKI/osoite_avain"
  LOKI="$LOKI" nohup python3 tools/testi/mock_osoite.py > "$LOKI/osoite.log" 2>&1 &
  echo $! > "$LOKI/osoite.pid"
  # beta.27: testi-IPTV (omat kanavat), portti 9700, nimi localhost.
  nohup python3 tools/testi/mock_iptv.py > "$LOKI/iptv.log" 2>&1 &
  echo $! > "$LOKI/iptv.pid"
  # beta.35: testi-media-epg (omien kanavien opas), portti 9800; lukee ytimen channels.xml:n.
  mkdir -p "$LOKI/epg"
  rm -f "$LOKI/epg/channels.xml"
  TESTI_EPG_KANAVAT="$LOKI/epg/channels.xml" nohup python3 tools/testi/mock_epg.py > "$LOKI/epg.log" 2>&1 &
  echo $! > "$LOKI/epg.pid"
  # 1.6: testi-Sonarr sillan takaa (puuttuvat jaksot), portti 9960.
  nohup python3 tools/testi/mock_sonarr.py > "$LOKI/sonarr.log" 2>&1 &
  echo $! > "$LOKI/sonarr.pid"
  # beta.44: testi-RomM (pelivirta), portti 9950.
  nohup python3 tools/testi/mock_romm.py > "$LOKI/romm.log" 2>&1 &
  echo $! > "$LOKI/romm.pid"
  # 1.8: testi-Radiopaja (kappaletoiveet), portti 9970.
  nohup python3 tools/testi/mock_radiopaja.py > "$LOKI/radiopaja.log" 2>&1 &
  echo $! > "$LOKI/radiopaja.pid"
  # 1.10: testi-Immich (Kuvat), portti 9980.
  nohup python3 tools/testi/mock_immich.py > "$LOKI/immich.log" 2>&1 &
  echo $! > "$LOKI/immich.pid"
fi
export DEPLEX_DEV=1 DEPLEX_LOG_FORMAT=text DEPLEX_LOG=${DEPLEX_LOG:-info,sqlx=warn}
export DEPLEX_PUBLIC_URL=http://localhost:8080 DEPLEX_LISTEN=127.0.0.1:8080
export DEPLEX_STATIC_DIR=${DEPLEX_STATIC_DIR:-$PWD/web/build}
export DEPLEX_DB_HOST=127.0.0.1 DEPLEX_DB_NAME=${DEPLEX_DB_NAME:-media} DEPLEX_DB_USER=media DEPLEX_DB_PASSWORD=kehitys
export DEPLEX_OIDC_ISSUER=http://127.0.0.1:9100/application/o/media/ DEPLEX_OIDC_CLIENT_ID=media-testi
export DEPLEX_OIDC_CLIENT_SECRET=testisalaisuus-testisalaisuus-1234
export DEPLEX_SESSION_KEY=000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f
export DEPLEX_PIN_PEPPER=f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff000102030405060708090a0b0c0d0e0f
export DEPLEX_JELLYFIN_URL=http://127.0.0.1:9200 DEPLEX_JELLYFIN_ADMIN_PASSWORD=yllapitajan-testisalasana
export DEPLEX_JELLYFIN_LIBRARIES="${TESTI_KIRJASTOT:-Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki}"
export DEPLEX_JELLYFIN_HWACCEL=nvenc
# Moduulit: kuvat (pääprofiili, terve), pilvi (pääprofiili, alhaalla), pelit (kaikki, terve).
export DEPLEX_MODULES="kuvat|Kuvat|http://127.0.0.1:9200/kuvat|http://127.0.0.1:9200/_test/moduuli/ok|paaprofiili;pilvi|Pilvi|http://127.0.0.1:9200/pilvi|http://127.0.0.1:9200/_test/moduuli/alas|paaprofiili;pelit|Pelit|http://127.0.0.1:9200/pelit|http://127.0.0.1:9200/_test/moduuli/ok|kaikki|koti:Pelit toimivat kotiverkossa, tulossa myöhemmin myös kodin ulkopuolelle."
# Kotiverkko (26.10.2026): pelit linkkinä vain näistä osoitteista (X-Real-Ip).
# beta.26: reitittimen osoite yhdyskäytäväksi (aliverkkoreitti meshistä ei näytä kotiverkon laitteelta).
# beta.44: pelivirta testi-RomM:stä (TESTI_ILMAN_ROMM=1 = ilman, kuten asennus ilman RomM:ää).
if [ -z "${TESTI_ILMAN_ROMM:-}" ]; then
  export DEPLEX_ROMM_URL=http://127.0.0.1:9950 DEPLEX_ROMM_TOKEN=testi-romm-avain
else
  unset DEPLEX_ROMM_URL DEPLEX_ROMM_TOKEN
fi
# 1.6: puuttuvat jaksot testi-Sonarrista (TESTI_ILMAN_SONARR=1 = ilman, kuten asennus ilman Sonarria).
if [ -z "${TESTI_ILMAN_SONARR:-}" ]; then
  export DEPLEX_SONARR_URL=http://127.0.0.1:9960
else
  unset DEPLEX_SONARR_URL
fi
# 1.8: kappaletoiveet testi-Radiopajaan. Oletuksena pois (TESTI_RADIO=1 = päällä), jotta muiden testien
# asetusvastaus ja kirjastot pysyvät ennallaan; radio_testi.py ajetaan omalla kirjastollaan (aja_testit.sh).
if [ -n "${TESTI_RADIO:-}" ]; then
  export DEPLEX_RADIO_URL=${TESTI_RADIO_URL:-http://127.0.0.1:9970} DEPLEX_RADIO_KEY=testi-radio-avain-123456 DEPLEX_RADIO_SYNC_S=${DEPLEX_RADIO_SYNC_S:-2}
else
  unset DEPLEX_RADIO_URL DEPLEX_RADIO_KEY DEPLEX_RADIO_SYNC_S
fi
# 1.10: Kuvat testi-Immichistä. Oletuksena pois (TESTI_IMMICH=1 = päällä), jotta muiden testien asetus- ja
# me-vastaukset pysyvät ennallaan.
if [ -n "${TESTI_IMMICH:-}" ]; then
  export DEPLEX_IMMICH_URL=http://127.0.0.1:9980 DEPLEX_IMMICH_PUBLIC_URL=https://kuvat.example.test
else
  unset DEPLEX_IMMICH_URL DEPLEX_IMMICH_PUBLIC_URL
fi
export DEPLEX_HOME_NETWORKS="10.20.0.0/22,100.64.0.0/10,10.20.0.1/32"
# beta.46: mainoskatkot (deplex-adbreaks-kontin .edl-tulokset); testit kirjoittavat tiedostot tähän kansioon.
export DEPLEX_MAINOKSET=${DEPLEX_MAINOKSET:-$LOKI/mainokset}
mkdir -p "$DEPLEX_MAINOKSET"
# beta.48: omat alkuteemavideot (ydin kirjoittaa latauksessa); katselukerta oletus 3 h, testit voivat lyhentää.
export DEPLEX_ALKUTEEMAT=${DEPLEX_ALKUTEEMAT-$LOKI/alkuteemat}
[ -n "$DEPLEX_ALKUTEEMAT" ] && mkdir -p "$DEPLEX_ALKUTEEMAT"
export DEPLEX_ALKUTEEMA_IKKUNA_S=${DEPLEX_ALKUTEEMA_IKKUNA_S:-10800}
# beta.43.2 (T4): X-Real-Ip vain luotetulta vertaiselta — testeissä localhost (testit tulevat 127.0.0.1:stä).
# beta.43.2 (B6): loki myös tiedostoon testikansioon (päivittäin vaihtuva media-ydin.log.YYYY-MM-DD).
export DEPLEX_PROXY_HOST=${DEPLEX_PROXY_HOST:-localhost} DEPLEX_LOG_DIR=${DEPLEX_LOG_DIR:-$LOKI}
# Suora TV: Ylen nettilähetys (läpivienti testipalvelimelta), antenni Jellyfinin kautta.
export DEPLEX_LIVETV_TUNERS="Yle (netti)|m3u|/livetv/yle.m3u|4;Antenni|hdhomerun|http://localhost:9200/_vbox|2"
export DEPLEX_LIVETV_GUIDE=/livetv/opas.xml DEPLEX_LIVETV_RECORDINGS=/tallenteet DEPLEX_LIVETV_PASSTHROUGH=127.0.0.1
# Varakanavat: Yle TV1 ja TV2 antennista, jos nettilähetys ei vastaa (testi-Jellyfinin 901 ja 902).
export DEPLEX_LIVETV_FALLBACK="1=901,2=902"
# beta.64: tekstitetty rinnakkaiskanava MTV3:lle (testi-Jellyfinin 913). Nelosella ei ole.
export DEPLEX_LIVETV_TEKSTITYS="3=913"
# beta.66: mainoskatko alkaa itsestään Nelosella (MTV3 on K7:n käsin avattavan katkon kanava).
export DEPLEX_LIVETV_AUTOKATKO="4=10"
# beta.27: omat kanavat. Kodin verkkotunnus testissä example.test (lista- ja kanavaosoitteet estetään).
export DEPLEX_LIVETV_OMAT=${TESTI_OMAT-1} DEPLEX_LIVETV_OMAT_ESTETYT=example.test
# beta.35: omien kanavien opas testi-media-epg:stä; pieni testihakemisto; haut 2 ja 5 s muutoksen jälkeen.
export DEPLEX_LIVETV_OMAT_OPAS=${TESTI_OMAT_OPAS-http://127.0.0.1:9800} DEPLEX_LIVETV_OMAT_OPAS_KANAVAT="$LOKI/epg/channels.xml"
export DEPLEX_LIVETV_OMAT_OPAS_HAKEMISTO=${TESTI_OMAT_OPAS_HAKEMISTO:-$PWD/tools/testi/epg_hakemisto_testi.tsv} DEPLEX_LIVETV_OMAT_OPAS_VIIVE=2,5
# Cast: testivastaanotin ja televisio, joka ei vastaa (suljettu portti).
export DEPLEX_CAST_DEVICES="olohuone|Olohuoneen telkkari|127.0.0.1:9301;keittio|Keittiön telkkari|127.0.0.1:9|yllapitaja,ryhma:role-ydinperhe"
# Seerr (beta.18): toiveet ja trailerit. TESTI_SEERR="" = ominaisuus pois.
export DEPLEX_SEERR_URL="${TESTI_SEERR-http://127.0.0.1:9400}" DEPLEX_SEERR_API_KEY=testi-seerr-avain DEPLEX_SEERR_WISH_USER=7
export DEPLEX_SEERR_IMAGES=http://127.0.0.1:9400/tmdb/t/p
# 1.5: YouTube-pikkukuvat jäljitelmästä (oikeasti https://i.ytimg.com).
export DEPLEX_YOUTUBE_KUVAT=http://127.0.0.1:9400
# beta.19: ylläpidon Tarkastele-linkki (Seerrin julkinen osoite).
export DEPLEX_SEERR_PUBLIC_URL=https://seerr.example.test
# Ylläpitäjän pääprofiilin toiveet tällä Seerr-käyttäjällä (oletus pois: sähköposti ratkaisee).
export DEPLEX_SEERR_ADMIN_USER="${TESTI_SEERR_ADMIN-}"
# beta.39: tekstitysten haku (testi-OpenSubtitles). TESTI_OS="" = ominaisuus pois. Rajat pieniksi, jotta ne voi testata.
if [ -n "${TESTI_OS-http://127.0.0.1:9900/api/v1}" ]; then
  export DEPLEX_OPENSUBTITLES_URL="${TESTI_OS-http://127.0.0.1:9900/api/v1}" DEPLEX_OPENSUBTITLES_USERNAME=testi-kayttaja
  export DEPLEX_OPENSUBTITLES_PASSWORD=testi-salasana-9 DEPLEX_OPENSUBTITLES_API_KEY=testi-os-avain-123
  export DEPLEX_SUBTITLES_PER_PROFILE="${TESTI_OS_PROFIILI:-4}" DEPLEX_SUBTITLES_PER_DAY="${TESTI_OS_PALVELIN:-6}"
else
  unset DEPLEX_OPENSUBTITLES_URL DEPLEX_OPENSUBTITLES_USERNAME DEPLEX_OPENSUBTITLES_PASSWORD DEPLEX_OPENSUBTITLES_API_KEY
fi
# beta.21: Matrix-ilmoitukset (testi-Matrix). TESTI_MATRIX="" = ominaisuus pois.
export DEPLEX_MATRIX_URL="${TESTI_MATRIX-http://127.0.0.1:9500}" DEPLEX_MATRIX_TOKEN="${TESTI_MATRIX_TOKEN-testi-matrix-avain}" DEPLEX_MATRIX_SERVER_NAME=example.test
# beta.26: osoitepalvelu (cast mesh-laitteelta). TESTI_OSOITE="" = ominaisuus pois.
if [ -n "${TESTI_OSOITE-http://127.0.0.1:9600/v1/osoite}" ]; then
  export DEPLEX_OSOITEPALVELU="${TESTI_OSOITE-http://127.0.0.1:9600/v1/osoite}" DEPLEX_OSOITE_AVAIN_FILE="$LOKI/osoite_avain"
else
  unset DEPLEX_OSOITEPALVELU DEPLEX_OSOITE_AVAIN_FILE
fi
# 1.3: uutuuksien havainnointi. Testeissä oletuksena pois (kierros ei sotke muiden testien Jellyfin-kyselylokia);
# uutuudet_testi.py ajetaan nopeilla väleillä (aja_testit.sh).
export DEPLEX_UUTUUS_ALKU_S=${DEPLEX_UUTUUS_ALKU_S:-86400} DEPLEX_UUTUUS_KIERROS_S=${DEPLEX_UUTUUS_KIERROS_S:-600}
export DEPLEX_UUTUUS_ASETTUMINEN_S=${DEPLEX_UUTUUS_ASETTUMINEN_S:-600} DEPLEX_UUTUUS_METATIEDOT_S=${DEPLEX_UUTUUS_METATIEDOT_S:-10800}
sleep 0.5
# YDIN_BIN: toinen ydin (esim. edellinen versio peruutustestissä).
nohup ${YDIN_BIN:-./target/debug/media-ydin} >> "$LOKI/ydin.log" 2>&1 &
echo $! > "$LOKI/ydin.pid"
for i in $(seq 1 40); do
  if curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:8080/readyz | grep -q 200; then echo "ydin valmis"; exit 0; fi
  sleep 0.25
done
echo "ydin ei käynnistynyt"; tail -30 "$LOKI/ydin.log"; exit 1
