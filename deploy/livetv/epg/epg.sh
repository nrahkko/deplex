#!/bin/sh
# media-epg (beta.35, päätös 2.11.2026: A): omien kanavien ohjelmaopas iptv-org:n hakijalla.
#
# Kääre virallisen ghcr.io/iptv-org/epg-kuvan päällä. Kuvan oma pm2-ajastin korvataan tällä, jotta
#   1. uusi opasvalinta haetaan minuutin sisällä: ydin kirjoittaa /epg/public/channels.xml:n, ja kääre
#      vertaa sen tiivistettä kerran minuutissa;
#   2. ajastetut haut ovat kiinteinä tunteina (EPG_TUNNIT, UTC; oletus 3 11 19 = 05, 13 ja 21 Suomen
#      talviaikaa), koska esim. nhl.com antaa vain yhden päivän kerrallaan;
#   3. vajaa haku ei korvaa toimivaa opasta: guide.xml vaihtuu vain, jos uusi tiedosto on kelvollinen.
# Tila: /epg/public/tila.json (ydin ja ylläpito lukevat). Loki: stdout.
# Ei verkkoa sisäänpäin paitsi `serve` portissa 3000 (ydin lukee guide.xml:n ja tila.json:n).
# Hakija lukee /epg/temp/data-kansion (sivustojen tiedot, aikavyöhykkeet) kuvasta: sitä ei saa peittää tmpfs:llä.
set -u
P=/epg/public
cd /epg
export HOME=/tmp npm_config_cache=/tmp/npm npm_config_update_notifier=false NO_UPDATE_NOTIFIER=1
TUNNIT=${EPG_TUNNIT:-"3 11 19"}
MAXC=${MAX_CONNECTIONS:-1}
VIIVE=${DELAY:-500}
AIKAKATK=${TIMEOUT:-30000}
PAIVAT=${DAYS:-}

loki() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) $*"; }

tila() {
	# tila(tulos, kanavia, ohjelmia, viesti)
	printf '{"tulos":"%s","haettu":"%s","kanavia":%s,"ohjelmia":%s,"viesti":"%s"}\n' \
		"$1" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$2" "$3" "$4" > "$P/tila.json.tmp" && mv "$P/tila.json.tmp" "$P/tila.json"
}

hae() {
	if [ ! -s "$P/channels.xml" ]; then
		loki "ei channels.xml:ää, ei hakua"
		tila "ei-kanavia" 0 0 "channels.xml puuttuu"
		return 0
	fi
	# grep -c tulostaa 0 ja palauttaa 1, kun osumia ei ole: "|| echo 0" tuottaisi "0 0".
	n=$(grep -c '<channel ' "$P/channels.xml" 2>/dev/null || true)
	n=${n:-0}
	if [ "$n" = 0 ]; then
		# Tyhjä opas: ydin on poistanut kaikki valinnat.
		printf '<?xml version="1.0" encoding="UTF-8"?>\n<tv generator-info-name="media-epg"></tv>\n' > "$P/guide.xml.tmp"
		mv "$P/guide.xml.tmp" "$P/guide.xml"
		tila "ok" 0 0 "ei valittuja kanavia"
		loki "ei valittuja kanavia: tyhjä opas"
		return 0
	fi
	loki "haku alkaa: $n kanavaa"
	rm -f "$P/guide.xml.tmp"
	# shellcheck disable=SC2086
	npm run --silent grab -- --channels="$P/channels.xml" --output="$P/guide.xml.tmp" \
		--maxConnections="$MAXC" --delay="$VIIVE" --timeout="$AIKAKATK" ${PAIVAT:+--days="$PAIVAT"} > /tmp/grab.log 2>&1
	rc=$?
	# Hakijan loki on pitkä; vain viimeiset rivit.
	tail -n 5 /tmp/grab.log | sed 's/^/  grab: /'
	if [ -s "$P/guide.xml.tmp" ] && grep -q '<tv' "$P/guide.xml.tmp"; then
		m=$(grep -c '<programme ' "$P/guide.xml.tmp" 2>/dev/null || true)
		m=${m:-0}
		mv "$P/guide.xml.tmp" "$P/guide.xml"
		tila "ok" "$n" "$m" "rc=$rc"
		loki "haku valmis: $n kanavaa, $m ohjelmaa (rc=$rc)"
	else
		rm -f "$P/guide.xml.tmp"
		tila "virhe" "$n" 0 "hakija ei tuottanut opasta (rc=$rc)"
		loki "haku epäonnistui (rc=$rc); vanha guide.xml säilyy"
	fi
}

tiiviste() { sha256sum "$P/channels.xml" 2>/dev/null | cut -c1-16; }

# Palvelin ytimelle (ETag, ei hakemistolistausta leikepöydälle).
npx --no-install serve -l 3000 -n -L "$P" > /tmp/serve.log 2>&1 &
loki "media-epg käynnissä: tunnit $TUNNIT UTC, yhteyksiä $MAXC, viive $VIIVE ms"

viime=$(tiiviste)
hae
tehty_tunti=$(date -u +%Y%m%d%H)
while :; do
	sleep 60
	nyt=$(tiiviste)
	tunti=$(date -u +%Y%m%d%H)
	h=$(date -u +%-H)
	if [ "$nyt" != "$viime" ]; then
		loki "channels.xml muuttui"
		viime=$nyt
		hae
		tehty_tunti=$tunti
		continue
	fi
	if [ "$tunti" != "$tehty_tunti" ]; then
		for t in $TUNNIT; do
			if [ "$t" = "$h" ]; then
				hae
				tehty_tunti=$tunti
				break
			fi
		done
	fi
done
