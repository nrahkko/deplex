#!/bin/sh
# Ajaa rajapinta- ja selaintestit puhtaalta pöydältä: uusi tietokanta, testipalvelimet, ydin.
# Vain kehityskoneelle (paikallinen Postgres, käyttäjä media / kehitys).
# Käyttö: sh tools/testi/aja_testit.sh [kuvakaappausten hakemisto]
set -e
cd "$(dirname "$0")/../.."
KUVAT=${1:-/tmp/media-kuvat}

uusi_kanta() {
  su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
  sh tools/testi/kaynnista.sh
}

echo "== Kanavalistat"
python3 tools/testi/kanavalistat_testi.py

echo "== Rajapintatestit"
uusi_kanta
python3 tools/testi/api_testi.py

echo "== Laitteet (pariliitos, beta.10)"
uusi_kanta
python3 tools/testi/laite_testi.py

echo "== Vikailmoitukset (beta.12–13)"
uusi_kanta
python3 tools/testi/ilmoitus_testi.py

echo "== Etätoisto, laatu, HEVC, sarjat ja sävykartoitus (beta.14)"
uusi_kanta
python3 tools/testi/toisto_testi.py

echo "== Elokuvien versiot, karuselli ja oppaan luokat (beta.15)"
uusi_kanta
python3 tools/testi/versiot_testi.py

echo "== Oma lista, jatko-osat ja seuraava jakso (beta.17)"
uusi_kanta
python3 tools/testi/lista_testi.py

echo "== Toiveet (Seerr) ja trailerit (beta.18)"
uusi_kanta
python3 tools/testi/toive_testi.py

echo "== Toiveiden hallinta (beta.19)"
uusi_kanta
python3 tools/testi/toive_hallinta_testi.py

echo "== Matrix-ilmoitukset (beta.21)"
uusi_kanta
python3 tools/testi/matrix_testi.py

echo "== Tilastot (beta.22)"
uusi_kanta
python3 tools/testi/tilasto_testi.py

echo "== Live: toistot, käyttäjät ja datavirta (beta.69)"
uusi_kanta
python3 tools/testi/live_testi.py

echo "== Ääni, jota laite ei osaa: suoran toiston esto (beta.69, vikailmoitus 93a14056)"
uusi_kanta
python3 tools/testi/eac3_testi.py

echo "== Tunnistuksen korjaus (1.1)"
uusi_kanta
python3 tools/testi/tunnistus_testi.py
uusi_kanta
python3 tools/testi/tunnistus_e2e.py "$KUVAT"

echo "== Henkilösivut, suodattimet ja kokoelmat (1.2)"
uusi_kanta
python3 tools/testi/henkilot_testi.py
uusi_kanta
python3 tools/testi/henkilot_e2e.py "$KUVAT"
uusi_kanta
python3 tools/testi/henkilolistat_e2e.py "$KUVAT"

echo "== Sama sarja useassa kansiossa (1.5.2)"
(export DEPLEX_VERSIOT_VALI_S=2; uusi_kanta; python3 tools/testi/sarjat_testi.py)

echo "== Puuttuvat jaksot ja niiden pyytäminen (1.6)"
uusi_kanta
python3 tools/testi/puuttuvat_testi.py

echo "== Kappaletoiveet Radiopajaan (1.8)"
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja" sh tools/testi/kaynnista.sh
python3 tools/testi/radio_testi.py

echo "== Radiopaja-osio: live-radio, podcastit, lisäykset (1.9)"
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja" sh tools/testi/kaynnista.sh
python3 tools/testi/radio_osio_testi.py

echo "== Uutuusilmoitukset ja Uutta sinulle (1.3)"
(export DEPLEX_UUTUUS_ALKU_S=1 DEPLEX_UUTUUS_KIERROS_S=1 DEPLEX_UUTUUS_ASETTUMINEN_S=0 DEPLEX_UUTUUS_METATIEDOT_S=4; uusi_kanta
 python3 tools/testi/uutuudet_testi.py)
(export DEPLEX_UUTUUS_ALKU_S=1 DEPLEX_UUTUUS_KIERROS_S=1 DEPLEX_UUTUUS_ASETTUMINEN_S=0 DEPLEX_UUTUUS_METATIEDOT_S=4; uusi_kanta
 python3 tools/testi/uutuudet_e2e.py "$KUVAT")

echo "== Arviot, suositukset ja yksityisyys (1.4)"
(export DEPLEX_SUOSITUS_ALKU_S=1 DEPLEX_SUOSITUS_VALI_S=2 DEPLEX_SUOSITUS_VAIHTELU=0 DEPLEX_SUOSITUS_VALIMUISTI_S=0; uusi_kanta
 python3 tools/testi/arviot_testi.py)
(export DEPLEX_SUOSITUS_ALKU_S=1 DEPLEX_SUOSITUS_VALI_S=2 DEPLEX_SUOSITUS_VAIHTELU=0 DEPLEX_SUOSITUS_VALIMUISTI_S=0; uusi_kanta
 python3 tools/testi/arviot_e2e.py "$KUVAT")

echo "== Omat kanavat (beta.27)"
uusi_kanta
python3 tools/testi/omat_testi.py
echo "== Läpivienti toisille palvelimille (beta.34)"
uusi_kanta
python3 tools/testi/lapivienti_testi.py

echo "== Yksityiset omat kanavat (beta.31)"
uusi_kanta
python3 tools/testi/yksityiset_testi.py

echo "== Omien kanavien ohjelmaopas (beta.35) ja kiinteät opaskanavat (beta.36)"
(export DEPLEX_LIVETV_OMAT_OPAS_KIINTEAT=$PWD/tools/testi/kiinteat_testi.channels.xml DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN=/livetv/epg/guide.xml; uusi_kanta)
python3 tools/testi/omat_opas_testi.py

echo "== Omien kanavien tallennus (1.11.0)"
(export DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN=/livetv/epg/guide.xml DEPLEX_LIVETV_OMAT_TALLENNUS=2 DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE=http://127.0.0.1:8080; uusi_kanta)
python3 tools/testi/tallennus_testi.py
(export DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN=/livetv/epg/guide.xml; uusi_kanta)
TESTI_TALLENNUS_POIS=1 python3 tools/testi/tallennus_testi.py

echo "== Jaetut omat kanavat (beta.37)"
uusi_kanta
python3 tools/testi/omat_jako_testi.py

echo "== Asetukset: soitin ja ylläpidon tilat (beta.33)"
uusi_kanta
python3 tools/testi/asetukset_testi.py

echo "== Etusivun rivit profiileittain (beta.43)"
uusi_kanta
python3 tools/testi/etusivu_testi.py

echo "== Pelivirta: pelirivit RomM:stä ja lapsen pelitila (beta.44)"
uusi_kanta
python3 tools/testi/pelit_testi.py

echo "== Profiilin ulkoasu: oma teema, tekstin koko, tiheys (beta.45)"
uusi_kanta
python3 tools/testi/ilme_testi.py

echo "== Alkuteema: Media-tunnus, omat videot, tiedotekortit, katselukerta (beta.48)"
(export DEPLEX_ALKUTEEMA_IKKUNA_S=3; uusi_kanta)
DEPLEX_ALKUTEEMA_IKKUNA_S=3 python3 tools/testi/alkuteema_testi.py

echo "== Alkuteema televisiolle (beta.53)"
uusi_kanta
python3 tools/testi/alkuteema_laite_testi.py

echo "== Aikajanan esikatselukuvat: Jellyfinin asetukset, muoto, arkit, oikeudet, yöajo (beta.49)"
uusi_kanta
python3 tools/testi/trickplay_testi.py

echo "== Lisämateriaalit ja kohtaukset (1.5)"
uusi_kanta
python3 tools/testi/lisamateriaalit_testi.py

echo "== Lataa tiedostona (beta.50) ja kortin kuva/nimi (beta.51)"
uusi_kanta
python3 tools/testi/lataus_testi.py
uusi_kanta
python3 tools/testi/kortti_e2e.py

echo "== Kioskitila: rajaus, antennikanavien raja, vierasistunto, Liitetyt laitteet (beta.52)"
uusi_kanta
python3 tools/testi/kioski_testi.py

echo "== Kioskikoodin hyväksyntä samasta verkosta ja puhelimesta (beta.57)"
uusi_kanta
python3 tools/testi/kioski_helpotus_testi.py
uusi_kanta
python3 tools/testi/kioski_e2e.py

echo "== Maisemateemat (beta.47)"
uusi_kanta
python3 tools/teemat/maisemat.py --vertaa web/src/lib/styles/app.css | tail -1
python3 tools/testi/teemat_testi.py

echo "== deplex-adbreaks: logokatkot.awk ja mainos.sh (beta.46)"
python3 tools/testi/mainos_testi.py

echo "== Mainoskatkot ja alkutunnukset: segmentit ja ohitusasetukset (beta.46)"
uusi_kanta
python3 tools/testi/segmentit_testi.py

echo "== Kanavalogon tunnistus mainoskatkon loppuun (beta.63)"
node --experimental-strip-types tools/testi/logo_testi.mjs 2>&1 | grep -v "ExperimentalWarning\|trace-warnings"

echo "== Suoran TV:n tekstitys antennikanavilla (beta.64)"
uusi_kanta
python3 tools/testi/tvteksti_testi.py
python3 tools/testi/teksti_testi.py

echo "== Tallenteiden tunnistus elokuviksi ja korjaus (beta.61)"
uusi_kanta
python3 tools/testi/tallenne_testi.py

echo "== Ääniraitojen lajit, kielijärjestys ja oletusvalinta (beta.43.3–43.4)"
uusi_kanta
python3 tools/testi/aaniraita_testi.py

echo "== Tekstitysten haku ja lisäys (beta.39)"
uusi_kanta
python3 tools/testi/tekstitys_testi.py

echo "== Tekstitysten hash-täsmäys ja automaattinen täyttö (beta.40)"
uusi_kanta
python3 tools/testi/tekstitys_hash_testi.py

echo "== Kirjastoon tulo ennen Jellyfinin skannausta (beta.22.1)"
(export DEPLEX_WISH_FIRST_SYNC_S=1 DEPLEX_WISH_RECHECK_S=2; uusi_kanta)
python3 tools/testi/saapuminen_testi.py

echo "== Etätoisto Media TV -sovellukseen (beta.23, cast vaihe 1)"
(export DEPLEX_TV_PRESENT_S=3; uusi_kanta)
python3 tools/testi/etatoisto_testi.py

echo "== Media-television kaukosäädin (1.7, cast vaihe 2)"
uusi_kanta
python3 tools/testi/kaukosaadin_testi.py

echo "== Etätoiston lupakysely ja kioskitelevisio (beta.55)"
(export DEPLEX_TV_PRESENT_S=3 DEPLEX_TV_LUPA_S=2; uusi_kanta)
python3 tools/testi/lupa_testi.py
(export DEPLEX_TV_PRESENT_S=3 DEPLEX_TV_LUPA_S=2; uusi_kanta)
python3 tools/testi/lupa_e2e.py "$KUVAT"

echo "== Toista telkkarissa puhelinsovelluksesta (beta.56)"
(export DEPLEX_TV_PRESENT_S=3 DEPLEX_TV_LUPA_S=2; uusi_kanta)
python3 tools/testi/mobiili_cast_testi.py

echo "== Profiilin avaus pääsyavaimella (beta.58)"
uusi_kanta
python3 tools/testi/avain_testi.py

echo "== TV-sovelluksen automaattinen päivitys (beta.25)"
(export DEPLEX_TV_JAKELU=/tmp/media-testi/tv-jakelu; mkdir -p "$DEPLEX_TV_JAKELU"; uusi_kanta)
TESTI_TV_JAKELU=/tmp/media-testi/tv-jakelu python3 tools/testi/paivitys_testi.py

echo "== Puhelinsovelluksen päivitys ja App Links (beta.57)"
(export DEPLEX_TV_JAKELU=/tmp/media-testi/tv-jakelu; rm -rf "$DEPLEX_TV_JAKELU"; mkdir -p "$DEPLEX_TV_JAKELU"; uusi_kanta)
TESTI_TV_JAKELU=/tmp/media-testi/tv-jakelu python3 tools/testi/mobiili_paivitys_testi.py

echo "== Cast mesh-laitteelta osoitepalvelun tunnisteella (beta.26)"
(export DEPLEX_TV_PRESENT_S=30; uusi_kanta)
python3 tools/testi/osoite_testi.py

if [ -n "${YDIN_BIN_VANHA:-}" ]; then
  # beta.52: YDIN_BIN_VANHA = tuotannon beta.51-kuvan ohjelma (de0af555…, kuva 685b7bd7…); migraation 27 peruutus.
  # (beta.49.2: YDIN_BIN_VANHA = beta.49.1-kuvan ohjelma (6b968816…), VANHA_VERSIO=0.1.0-beta.49.1; peruutus49_testi.py.)
  # (beta.49.1: YDIN_BIN_VANHA = beta.49-kuvan ohjelma (95552a97…), VANHA_VERSIO=0.1.0-beta.49.) (beta.49: YDIN_BIN_VANHA = beta.48-kuvan ohjelma (f1e613f1…); esikatselukuvat pois DEPLEX_TRICKPLAY=0:lla ennen vanhaa kuvaa.)
  # (Aiemmat: peruutus48_testi.py beta.48 ↔ beta.47 migraation 26 peruutuksella (binääri 7704a235…), peruutus47_testi.py beta.47 ↔ beta.46 maisemateemojen peruutuksella ilman migraatiota (binääri 7295b565…), peruutus46_testi.py beta.46 ↔ beta.45 migraation 25 peruutuksella (binääri 2ebddc85…), peruutus45_testi.py beta.45 ↔ beta.44 migraation 24 peruutuksella (binääri 4efc2649…), peruutus44_testi.py beta.44 ↔ beta.43.6 migraation 23 peruutuksella (binääri 652fd0de…), peruutus436_testi.py beta.43.6 ↔ beta.43.5 B15-vian toistolla (binääri 1b664b25…), peruutus435_testi.py beta.43.5 → beta.43.4 ilman migraatioita (binääri f84cff07…), peruutus434_testi.py beta.43.4 → beta.43.3 migraation 22 peruutuksella (binääri 108c6f25…), peruutus433_testi.py beta.43.3 → beta.43.2 ilman migraatioita (binääri 180f85dd…), peruutus432_testi.py beta.43.2 → beta.43.1 ilman migraatioita (binääri 2ac69f3f…), peruutus431_testi.py beta.43.1 → beta.43 ilman migraatioita (binääri 8379ffdb…), peruutus43_testi.py beta.43 → beta.42 migraation 21 peruutuksella (binääri ac73e54a…), peruutus42_testi.py beta.42 → beta.40 migraation 19 peruutuksella (binääri fd92fb67…), peruutus37_testi.py beta.37 → beta.36 migraation 15 peruutuksella (binääri 276163ee…), peruutus35_testi.py beta.35 → beta.34.3 migraation 14 peruutuksella, peruutus34_testi.py beta.34 → beta.33.1 migraation 13 peruutuksella, peruutus33_testi.py beta.33 → beta.32 migraation 12 peruutuksella, peruutus31_testi.py beta.31 → beta.30 migraation 11 peruutuksella, peruutus27_testi.py beta.27 → beta.26 migraation 10 peruutuksella, peruutus26_testi.py beta.26 → beta.25 ilman migraatioita, peruutus25_testi.py beta.25 → beta.24 ilman migraatioita, peruutus24_testi.py beta.24 → beta.23.1 ilman migraatioita, peruutus23_1_testi.py beta.23.1 → beta.23 ilman migraatioita, peruutus23_testi.py beta.23 → beta.22.1 ilman migraatioita, peruutus22_1_testi.py beta.22.1 → beta.22 ilman migraatioita, peruutus22_testi.py beta.22 → beta.21 migraation 9 peruutuksella, peruutus21_testi.py beta.21 → beta.20 migraation 8 peruutuksella, peruutus20_testi.py beta.20 → beta.19 ilman migraatioita, peruutus19_testi.py beta.19 → beta.18 migraation 7 peruutuksella, peruutus18_testi.py beta.18 → beta.17, peruutus17_testi.py beta.17 → beta.16, peruutus16_testi.py beta.16 → beta.15, peruutus15_testi.py beta.15 → beta.14, peruutus14_testi.py beta.14 → beta.13.1,
  # peruutus6_testi.py beta.13 → beta.12, peruutus5_testi.py beta.12 → beta.11,
  # peruutus_testi.py beta.10 → beta.9; kukin edeltäjänsä binäärillä.)
  # beta.69: YDIN_BIN_VANHA = tuotannon beta.67-kuvan ohjelma (kuva 15b63689…); migraation 31 peruutus.
  # (beta.58: peruutus58_testi.py beta.58 ↔ beta.57 migraation 29 peruutuksella (binääri c4f9ae65…).)
  # (beta.52: peruutus52_testi.py beta.52 ↔ beta.51 migraation 27 peruutuksella (binääri de0af555…).)
  echo "== Paluu beta.69 → beta.67 → beta.69 (migraation 31 peruutus: Live-koosteet)"
  uusi_kanta
  YDIN_BIN="${YDIN_BIN:-$PWD/target/release/media-ydin}" python3 tools/testi/peruutus69_testi.py
fi

if [ -n "${YDIN_BIN_170:-}" ]; then
  # 1.8.0: YDIN_BIN_170 = 1.7.0:n ohjelma (commit 5c1c2e7); migraation 35 peruutus (kappaletoiveet).
  echo "== Paluu 1.8.0 → 1.7.0 → 1.8.0 (migraation 35 peruutus: kappaletoiveet)"
  su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
  (export TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja"
   sh tools/testi/kaynnista.sh
   YDIN_BIN="$PWD/target/debug/media-ydin" YDIN_BIN_VANHA="$YDIN_BIN_170" python3 tools/testi/peruutus180_testi.py)
fi

if [ -n "${YDIN_BIN_180:-}" ]; then
  # 1.9.0: YDIN_BIN_180 = 1.8.0:n ohjelma (commit 80bc022); migraation 36 peruutus (Radiopaja-osio).
  echo "== Paluu 1.9.0 → 1.8.0 → 1.9.0 (migraation 36 peruutus: Radiopaja-osio)"
  su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
  (export TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja"
   sh tools/testi/kaynnista.sh
   YDIN_BIN="$PWD/target/debug/media-ydin" YDIN_BIN_VANHA="$YDIN_BIN_180" python3 tools/testi/peruutus190_testi.py)
fi

echo "== Profiilin vaihto kesken Jellyfin-pyynnön (B15, beta.43.6)"
uusi_kanta
python3 tools/testi/b15_testi.py

echo "== Kirjastojen yhdistäminen"
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
python3 tools/testi/kirjastot_testi.py

if python3 -c "import playwright" 2>/dev/null; then
  echo "== Selaintestit"
  uusi_kanta
  python3 tools/testi/e2e_testi.py "$KUVAT"
  echo "== Hyväksyntäsivu /liita (beta.10)"
  uusi_kanta
  python3 tools/testi/liita_e2e.py "$KUVAT"
  echo "== Vikailmoitukset selaimessa (beta.12–13)"
  uusi_kanta
  python3 tools/testi/ilmoitus_e2e.py "$KUVAT"
  echo "== Laatuvalinta selaimessa (beta.14)"
  uusi_kanta
  python3 tools/testi/laatu_e2e.py "$KUVAT"
  echo "== Karuselli, versiovalinta ja oppaan luokat selaimessa (beta.15)"
  uusi_kanta
  python3 tools/testi/versiot_e2e.py "$KUVAT"
  echo "== Oma lista ja seuraavan jakson laskuri selaimessa (beta.17)"
  uusi_kanta
  python3 tools/testi/jatko_e2e.py "$KUVAT"
  echo "== Trailerit ja toiveet selaimessa (beta.18)"
  uusi_kanta
  python3 tools/testi/toive_e2e.py "$KUVAT"
  echo "== Toiveiden hallinta selaimessa (beta.19)"
  uusi_kanta
  python3 tools/testi/toive_hallinta_e2e.py "$KUVAT"
  echo "== Kappaletoiveet selaimessa (1.8)"
  su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
  TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja" sh tools/testi/kaynnista.sh
  python3 tools/testi/radio_e2e.py "$KUVAT"
  echo "== Radiopaja-osio selaimessa (1.9)"
  su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
  TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja" sh tools/testi/kaynnista.sh
  python3 tools/testi/radio_osio_e2e.py "$KUVAT"
  echo "== Pitkä kuvaus kohdesivulla (1.9.1)"
  uusi_kanta
  python3 tools/testi/kuvaus_e2e.py "$KUVAT"
  echo "== Tilastot selaimessa (beta.22)"
  uusi_kanta
  python3 tools/testi/tilasto_e2e.py "$KUVAT"
  echo "== Live selaimessa (beta.69)"
  uusi_kanta
  python3 tools/testi/live_e2e.py "$KUVAT"
  echo "== Aikajanan klikkaus ja veto (beta.69, vikailmoitus 7bbd2bf7)"
  uusi_kanta
  python3 tools/testi/kelaus_e2e.py "$KUVAT"
  echo "== Etätoisto selaimessa (beta.23)"
  (export DEPLEX_TV_PRESENT_S=3; uusi_kanta)
  python3 tools/testi/etatoisto_e2e.py "$KUVAT"
  echo "== Televisiot ja TV-sovelluksen jakelu selaimessa (beta.25)"
  (export DEPLEX_TV_JAKELU=/tmp/media-testi/tv-jakelu; rm -rf "$DEPLEX_TV_JAKELU"; mkdir -p "$DEPLEX_TV_JAKELU"; uusi_kanta)
  TESTI_TV_JAKELU=/tmp/media-testi/tv-jakelu python3 tools/testi/paivitys_e2e.py "$KUVAT"
  echo "== Cast mesh-puhelimesta selaimessa (beta.26)"
  (export DEPLEX_TV_PRESENT_S=30; uusi_kanta)
  python3 tools/testi/osoite_e2e.py "$KUVAT"
  echo "== Omat kanavat selaimessa (beta.27)"
  uusi_kanta
  python3 tools/testi/omat_e2e.py "$KUVAT"
  echo "== Ylläpito kodin ulkopuolelta selaimessa (beta.28, CrowdSec-esto 1.11.2026)"
  uusi_kanta
  python3 tools/testi/yllapito_e2e.py "$KUVAT"
  echo "== Profiilin avaus pääsyavaimella selaimessa (beta.58)"
  uusi_kanta
  python3 tools/testi/avain_e2e.py "$KUVAT"
  echo "== Kielivalinta selaimessa (beta.29)"
  uusi_kanta
  python3 tools/testi/kieli_e2e.py "$KUVAT"
  echo "== Yksityiset omat kanavat selaimessa (beta.31)"
  uusi_kanta
  python3 tools/testi/yksityiset_e2e.py "$KUVAT"
  echo "== Asetukset-sivu selaimessa (beta.33)"
  uusi_kanta
  python3 tools/testi/asetukset_e2e.py "$KUVAT"
  echo "== Omien kanavien ohjelmaopas selaimessa (beta.35)"
  uusi_kanta
  python3 tools/testi/omat_opas_e2e.py "$KUVAT"
  echo "== Omien kanavien tallennus selaimessa (1.11.0)"
  (export DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN=/livetv/epg/guide.xml DEPLEX_LIVETV_OMAT_TALLENNUS=2 DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE=http://127.0.0.1:8080; uusi_kanta)
  python3 tools/testi/tallennus_e2e.py "$KUVAT"
  echo "== Jaetut omat kanavat selaimessa (beta.37)"
  uusi_kanta
  python3 tools/testi/omat_jako_e2e.py "$KUVAT"
  echo "== Selaimen etätoisto (beta.38)"
  uusi_kanta
  python3 tools/testi/etalaite_e2e.py "$KUVAT"
  echo "== Tekstitysten haku ja lisäys selaimessa (beta.39)"
  uusi_kanta
  python3 tools/testi/tekstitys_e2e.py "$KUVAT"
  echo "== Tekstityksen korkeus selaimessa (beta.42)"
  uusi_kanta
  python3 tools/testi/tekstitys_korkeus_e2e.py "$KUVAT"
  echo "== Etusivun rivit selaimessa (beta.43)"
  uusi_kanta
  python3 tools/testi/etusivu_e2e.py "$KUVAT"
  echo "== Ääniraidat selaimessa (beta.43.3)"
  uusi_kanta
  python3 tools/testi/aaniraita_e2e.py "$KUVAT"
  echo "== Pelirivit selaimessa (beta.44)"
  uusi_kanta
  python3 tools/testi/pelit_e2e.py "$KUVAT"
  echo "== Profiilin ulkoasu selaimessa (beta.45)"
  uusi_kanta
  python3 tools/testi/ilme_e2e.py "$KUVAT"
  echo "== Alkuteema selaimessa (beta.48)"
  (export DEPLEX_ALKUTEEMA_IKKUNA_S=3; uusi_kanta)
  DEPLEX_ALKUTEEMA_IKKUNA_S=3 python3 tools/testi/alkuteema_e2e.py "$KUVAT"
  echo "== Aikajanan esikatselukuvat selaimessa (beta.49)"
  uusi_kanta
  python3 tools/testi/trickplay_e2e.py "$KUVAT"
  echo "== Maisemateemat selaimessa (beta.47)"
  uusi_kanta
  python3 tools/testi/teemat_e2e.py "$KUVAT"
  echo "== Tallenteiden tunnistus selaimessa (beta.61)"
  uusi_kanta
  python3 tools/testi/tallenne_e2e.py "$KUVAT"
  echo "== Antennikanavan tekstitysvalinta selaimessa (beta.64)"
  uusi_kanta
  python3 tools/testi/tvteksti_e2e.py "$KUVAT"
  echo "== Mainoskatkon näkymä suorassa lähetyksessä (beta.62)"
  uusi_kanta
  python3 tools/testi/katko_e2e.py "$KUVAT"
  echo "== Mainosten ja alkutunnusten ohitus soittimessa (beta.46)"
  uusi_kanta
  python3 tools/testi/segmentit_e2e.py "$KUVAT"
  echo "== Lisämateriaalit ja kohtaukset selaimessa (1.5)"
  uusi_kanta
  python3 tools/testi/lisamateriaalit_e2e.py "$KUVAT"
  echo "== Puuttuvat jaksot ja tekstityksen ajoitus selaimessa (1.6)"
  uusi_kanta
  python3 tools/testi/v160_e2e.py "$KUVAT"
else
  echo "Playwright puuttuu: selaintestit ohitettu."
fi

echo "== Kuvat (Immich, 1.10)"
(export TESTI_IMMICH=1; uusi_kanta; python3 tools/testi/kuvat_testi.py)
(export TESTI_IMMICH=1; uusi_kanta; python3 tools/testi/kuvat_e2e.py "$KUVAT")
