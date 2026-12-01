#!/bin/sh
# media-opas: ohjelmaopas Jellyfinille (päätös 19.10.2026: tv_grab_fi, lähde telkku.com).
#
# Hakee 8 päivän oppaan käynnistyksessä ja sen jälkeen joka yö klo 03.15.
# Uusi opas otetaan käyttöön vain, jos siinä on riittävästi ohjelmia: epäonnistunut
# tai vajaa haku ei koskaan korvaa toimivaa opasta. Tila kirjoitetaan tiedostoon
# /livetv/opas.tila (avain=arvo), jota valvonta ja ydin voivat lukea.
set -u

# Hakija XMLTV:n päähaarasta (ks. Dockerfile ja tv_grab_fi/SOURCE.md).
HAKIJA="perl /opt/tv_grab_fi/tv_grab_fi.pl"
OPAS=/livetv/opas.xml
ASETUS=/livetv/tv_grab_fi.conf
TILA=/livetv/opas.tila
VALIMUISTI=/tmp/tv_grab_fi.cache
VAHIMMAIS=${OPAS_VAHIMMAIS:-50}

loki() { echo "$(date '+%Y-%m-%dT%H:%M:%S%z') $*"; }

kirjoita_tila() {
	# $1 = tulos (ok/virhe/vajaa), $2 = ohjelmia, $3 = viesti
	edellinen=$(sed -n 's/^viimeisin_onnistunut=//p' "$TILA" 2>/dev/null)
	[ "$1" = ok ] && edellinen=$(date +%s)
	{
		echo "tulos=$1"
		echo "ohjelmia=$2"
		echo "viimeisin_yritys=$(date +%s)"
		echo "viimeisin_onnistunut=${edellinen:-0}"
		echo "viesti=$3"
	} > "$TILA.uusi" && mv -f "$TILA.uusi" "$TILA"
}

hae() {
	uusi="$OPAS.uusi"
	rm -f "$uusi"
	if $HAKIJA --config-file "$ASETUS" --days 8 --quiet --cache "$VALIMUISTI" --output "$uusi"; then
		# grep -c tulostaa 0 ja palauttaa 1, kun osumia ei ole.
		n=$(grep -c '<programme ' "$uusi" 2>/dev/null)
		[ -n "$n" ] || n=0
		if [ "$n" -ge "$VAHIMMAIS" ]; then
			mv -f "$uusi" "$OPAS"
			loki "opas päivitetty: $n ohjelmaa"
			kirjoita_tila ok "$n" "opas päivitetty"
		else
			rm -f "$uusi"
			loki "VAROITUS: liian vähän ohjelmia ($n < $VAHIMMAIS), vanha opas säilyy"
			kirjoita_tila vajaa "$n" "liian vähän ohjelmia, vanha opas säilyy"
		fi
	else
		rm -f "$uusi"
		loki "VIRHE: tv_grab_fi epäonnistui, vanha opas säilyy"
		kirjoita_tila virhe 0 "tv_grab_fi epäonnistui"
	fi
}

seuraava_ajo() {
	nyt=$(date +%s)
	tanaan=$(date -d 'today 03:15' +%s)
	if [ "$nyt" -lt "$tanaan" ]; then echo "$tanaan"; else date -d 'tomorrow 03:15' +%s; fi
}

loki "media-opas käynnistyi ($($HAKIJA --version 2>/dev/null | head -1))"
# Deplex: ensimmäisellä kerralla kuvan oletuskanavat (19 kanavaa), jos kansiossa ei ole omaa listaa.
if [ ! -f "$ASETUS" ]; then
	if cp /opt/tv_grab_fi.conf.oletus "$ASETUS" 2>/dev/null; then
		loki "kanavalista puuttui: oletuslista kopioitu ($ASETUS)"
	else
		loki "kanavalista puuttuu eikä sitä voitu kopioida ($ASETUS): onko /livetv kirjoitettava?"
	fi
fi
hae
# Kertahaku (asennus ja vianetsintä): docker run --rm ... media-opas kerran
[ "${1:-}" = kerran ] && exit 0
while :; do
	odota=$(( $(seuraava_ajo) - $(date +%s) ))
	[ "$odota" -lt 60 ] && odota=60
	sleep "$odota"
	hae
done
