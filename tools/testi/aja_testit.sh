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

echo "== Elokuvat ja Sarjat -näkymä televisioihin (0.43.0)"
uusi_kanta
python3 tools/testi/nakyma_testi.py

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

echo "== Radiopajan osat kytkiminä ja kirjaston luonti (Deplex 0.14–0.15)"
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
TESTI_RADIO=1 DEPLEX_RADIO_RECORDING=0 DEPLEX_RADIO_PODCASTS=0 sh tools/testi/kaynnista.sh
DEPLEX_RADIO_PODCASTS=0 python3 tools/testi/radio_nauhoitus_testi.py
su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
TESTI_RADIO=1 DEPLEX_RADIO_RECORDING=0 DEPLEX_RADIO_LIVE=0 sh tools/testi/kaynnista.sh
DEPLEX_RADIO_LIVE=0 python3 tools/testi/radio_nauhoitus_testi.py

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

echo "== Järjestelmäasetukset velhosta ja ylläpidosta (Deplex 0.3)"
(export TESTI_VAPAA=1; uusi_kanta)
python3 tools/testi/jarjestelma_testi.py
echo "== Järjestelmäasetukset: tallennusviritin ylläpidon virittimien rinnalla (Deplex 0.21.0)"
# Ympäristö myös testille: testi käynnistää ytimen välillä uudelleen.
(export TESTI_VAPAA=1 DEPLEX_LIVETV_OMAT_OPAS_JELLYFIN=/livetv/epg/guide.xml DEPLEX_LIVETV_OMAT_TALLENNUS=2 DEPLEX_LIVETV_OMAT_TALLENNUS_OSOITE=http://127.0.0.1:8080 TESTI_TALLENNUS_VIRITIN=1
 uusi_kanta; python3 tools/testi/jarjestelma_testi.py)

echo "== Paikallisten tilien turvatarkistukset (Deplex J6)"
(export TESTI_VAPAA=1; uusi_kanta)
python3 tools/testi/tili_testi.py

echo "== Varmuuskopio ja palautus (0.33.0)"
(export TESTI_VAPAA=1; uusi_kanta)
python3 tools/testi/varmuuskopio_testi.py

echo "== Liitännäiset API-avaimilla ja palvelinriippumaton OIDC (Deplex 0.3)"
uusi_kanta
python3 tools/testi/liitannaiset_testi.py

echo "== Lataa tiedostona (beta.50)"
uusi_kanta
python3 tools/testi/lataus_testi.py

echo "== Matkaversiot (0.28.0)"
uusi_kanta
python3 tools/testi/matka_testi.py

echo "== Pelivirta: pelirivit RomM:stä ja lapsen pelitila (beta.44)"
uusi_kanta
python3 tools/testi/pelit_testi.py

echo "== Profiilin ulkoasu: oma teema, tekstin koko, tiheys (beta.45)"
uusi_kanta
python3 tools/testi/ilme_testi.py

echo "== Alkuteema: Deplex-tunnus, omat videot, tiedotekortit, katselukerta (beta.48)"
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

echo "== Unohtuneet antennilähetykset suljetaan (0.42.3)"
(export DEPLEX_VIRITIN_HILJAA_S=4; uusi_kanta)
python3 tools/testi/virittimet_testi.py

echo "== Etätoisto Media TV -sovellukseen (beta.23, cast vaihe 1)"
(export DEPLEX_TV_PRESENT_S=3; uusi_kanta)
python3 tools/testi/etatoisto_testi.py

echo "== Media-television kaukosäädin (1.7, cast vaihe 2)"
uusi_kanta
python3 tools/testi/kaukosaadin_testi.py

echo "== Etätoiston lupakysely ja kioskitelevisio (media beta.55)"
(export DEPLEX_TV_PRESENT_S=3 DEPLEX_TV_LUPA_S=2; uusi_kanta)
python3 tools/testi/lupa_testi.py
(export DEPLEX_TV_PRESENT_S=3 DEPLEX_TV_LUPA_S=2; uusi_kanta)
python3 tools/testi/lupa_e2e.py "$KUVAT"

echo "== Toista telkkarissa puhelinsovelluksesta (media beta.56)"
(export DEPLEX_TV_PRESENT_S=3 DEPLEX_TV_LUPA_S=2; uusi_kanta)
python3 tools/testi/mobiili_cast_testi.py

echo "== Profiilin avaus pääsyavaimella (media beta.58)"
uusi_kanta
python3 tools/testi/avain_testi.py

echo "== TV-sovelluksen automaattinen päivitys (beta.25)"
(export DEPLEX_TV_JAKELU=/tmp/media-testi/tv-jakelu; mkdir -p "$DEPLEX_TV_JAKELU"; uusi_kanta)
TESTI_TV_JAKELU=/tmp/media-testi/tv-jakelu python3 tools/testi/paivitys_testi.py

echo "== Puhelinsovelluksen päivitys ja App Links (media beta.57)"
(export DEPLEX_TV_JAKELU=/tmp/media-testi/tv-jakelu; rm -rf "$DEPLEX_TV_JAKELU"; mkdir -p "$DEPLEX_TV_JAKELU"; uusi_kanta)
TESTI_TV_JAKELU=/tmp/media-testi/tv-jakelu python3 tools/testi/mobiili_paivitys_testi.py

echo "== Profiilin vaihto kesken Jellyfin-pyynnön (B15, beta.43.6)"
uusi_kanta
python3 tools/testi/b15_testi.py

echo "== Yhden komennon asennus (install.sh, Docker-jäljitelmä; 0.5)"
sh tools/testi/asentaja_testi.sh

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
  echo "== Asenna sovellukseksi tietokoneella (0.4)"
  uusi_kanta
  python3 tools/testi/asenna_e2e.py "$KUVAT"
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
  echo "== ASS-tekstitykset selaimessa (0.17.0)"
  uusi_kanta
  python3 tools/testi/ass_e2e.py "$KUVAT"
  echo "== Päivitysten tarkistus ylläpidossa (0.18.0)"
  uusi_kanta
  python3 tools/testi/paivitykset_e2e.py "$KUVAT"
  echo "== Tilan alivalikko ja asetushaku (0.19.0)"
  uusi_kanta
  python3 tools/testi/tila_alivalikko_e2e.py "$KUVAT"
  echo "== Varmuuskopio ylläpidossa selaimessa (0.33.0)"
  uusi_kanta
  python3 tools/testi/varmuuskopio_e2e.py "$KUVAT"
  echo "== Yläpalkin ryhmät ja asetusten alivalikot (0.20.0)"
  su postgres -c "psql -q -c 'drop database if exists media with (force)' -c 'create database media owner media'"
  TESTI_RADIO=1 TESTI_KIRJASTOT="Elokuvat|movies|/media/elokuvat;Sarjat|tvshows|/media/sarjat;Musiikki|music|/media/musiikki;Radiopaja|music|/media/radiopaja" sh tools/testi/kaynnista.sh
  python3 tools/testi/valikko_e2e.py "$KUVAT"
  echo "== Asennusvelho selaimessa (Deplex 0.3)"
  (export TESTI_VAPAA=1; uusi_kanta)
  python3 tools/testi/velho_e2e.py "$KUVAT"
  echo "== Salasanan palautus selaimessa (0.33.0)"
  python3 tools/testi/palautus_e2e.py "$KUVAT"
  echo "== Kortin kuva ja nimi erikseen selaimessa (beta.51)"
  uusi_kanta
  python3 tools/testi/kortti_e2e.py "$KUVAT"
  echo "== Etusivun rivit selaimessa (beta.43)"
  uusi_kanta
  python3 tools/testi/etusivu_e2e.py "$KUVAT"
  echo "== Ääniraidat selaimessa (beta.43.3)"
  uusi_kanta
  python3 tools/testi/aaniraita_e2e.py "$KUVAT"
  echo "== Kohdesivun ääni- ja tekstitysvalikot (0.26.0)"
  uusi_kanta
  python3 tools/testi/kohdevalinta_e2e.py "$KUVAT"
  echo "== Kohteen sivun toiminnot: rivit, Lataa-valinta, kauden lataus, arviokysely (0.33.0)"
  uusi_kanta
  python3 tools/testi/kohde_toiminnot_e2e.py "$KUVAT"
  echo "== Matkalataukset selaimessa (0.28.0)"
  uusi_kanta
  python3 tools/testi/matka_sovellus_e2e.py
  echo "== Sovellusten lataus asetuksissa (0.27.0)"
  uusi_kanta
  python3 tools/testi/sovelluslataus_e2e.py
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

# 0.23.0: puhelinsovelluksen selainistunto laitteen istunnosta ja verkkokäyttöliittymä sovelluksen sisällä.
echo "== Laitteen selainistunto (0.23.0)"
uusi_kanta
python3 tools/testi/verkkosiirto_testi.py
echo "== Android-silta (0.23.0)"
uusi_kanta
python3 tools/testi/android_e2e.py
echo "== Sailfish-sovellus (0.23.0)"
uusi_kanta
python3 tools/testi/sailfish_api_testi.py
echo "== Sailfish-paketin riippuvuudet (0.32.1)"
python3 tools/testi/sailfish_spec_testi.py
echo "== Sailfish-sovelluksen lataukset ja päivitys (0.30.0)"
uusi_kanta
python3 tools/testi/sailfish_lataus_testi.py

# 0.22.0: työpöytäsovellus (oikea WebKitGTK-ikkuna Xvfb:ssä, mpv-jäljitelmä). Vain jos työkalut ja sovellus löytyvät.
# 0.40.2: testit, jotka puuttuivat ajajasta (kirjastojen hallinta 0.9–0.30, ulkoasut 0.37, tekoäly 0.38–0.39).
echo "== Kirjastojen hallinta (0.30.0)"
uusi_kanta
python3 tools/testi/kirjastohallinta_testi.py

echo "== Kirjastot ja yksityinen näkymä selaimessa (0.9.0)"
uusi_kanta
python3 tools/testi/kirjastot_e2e.py "$KUVAT"

echo "== Ulkoasut selaimessa (0.37.0)"
uusi_kanta
python3 tools/testi/ulkoasut_e2e.py "$KUVAT"

echo "== Tekoäly A: merkityshaku (0.38.0)"
(export TESTI_AI=1; uusi_kanta)
python3 tools/testi/tekoaly_testi.py
(export TESTI_AI=1; uusi_kanta)
python3 tools/testi/tekoaly_e2e.py "$KUVAT"

echo "== Tekoäly B: kielimalli (0.39.0, 0.40.2)"
uusi_kanta
python3 tools/testi/kielimalli_testi.py
uusi_kanta
python3 tools/testi/kielimalli_e2e.py "$KUVAT"

echo "== Tekoälyavustaja: ohje, tunnisteet ja MCP (0.42.0)"
python3 tools/julkaisu/avustaja.py
uusi_kanta
python3 tools/testi/avustaja_testi.py
uusi_kanta
python3 tools/testi/avustaja_e2e.py "$KUVAT"

if command -v Xvfb >/dev/null && command -v WebKitWebDriver >/dev/null && command -v tauri-driver >/dev/null \
  && [ -x "${DESKTOP_BIN:-desktop/target/debug/deplex-desktop}" ]; then
  echo "== Työpöytäsovellus (0.22.0)"
  uusi_kanta
  python3 tools/testi/tyopoyta_e2e.py
  echo "== Upotettu toisto (0.34.0, libmpv ikkunassa)"
  uusi_kanta
  python3 tools/testi/upotus_e2e.py
  echo "== TV-asennin (0.25.0)"
  python3 tools/testi/tv_asennin_e2e.py
  echo "== Työpöytäsovelluksen lataukset (0.29.0)"
  uusi_kanta
  python3 tools/testi/tyopoyta_lataus_e2e.py
  echo "== Päivitysilmoitus ja työpöydän päivitys (0.29.0)"
  uusi_kanta
  python3 tools/testi/tyopoyta_paivitys_e2e.py
else
  echo "Työpöytäsovelluksen testi ohitettu (Xvfb, WebKitWebDriver, tauri-driver tai desktop/target/debug/deplex-desktop puuttuu)."
fi

# Samsungin kevyt sovellus (tizen/): käännösten eheys, lataaja (0.25.0) ja koko sovellus kaukosäätimen näppäimillä (0.43.0).
kevyt() {
  command python3 tizen/testi/valityspalvelin.py 8790 > /tmp/valityspalvelin.log 2>&1 &
  VP=$!
  sleep 1
  KUVAT="$KUVAT/kevyt" python3 "tizen/testi/$1" || { kill $VP; exit 1; }
  kill $VP 2>/dev/null || true
  wait $VP 2>/dev/null || true
}
echo "== Samsung-sovellus: käännökset ja lataaja"
python3 tizen/testi/tekstit_testi.py
kevyt lataaja_e2e.py
echo "== Samsung-sovellus: koko käyttöliittymä"
uusi_kanta
kevyt kevyt_e2e.py
echo "== Samsung-sovellus: ohjelmaopas ja pitkät listat"
uusi_kanta
kevyt opas_e2e.py
uusi_kanta
kevyt pitkat_listat_e2e.py
echo "== Samsung-sovellus: kielet ja laadun lasku"
uusi_kanta
kevyt kieli_laatu_e2e.py
echo "== Samsung-sovellus: etätoisto puhelimesta"
(export KEVYT_IP=10.20.3.17 DEPLEX_TV_PRESENT_S=3; uusi_kanta; kevyt etatoisto_e2e.py)
