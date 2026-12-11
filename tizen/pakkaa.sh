#!/bin/sh
# Paketoi Deplex kevyt -sovelluksen Samsung-televisiolle (ajetaan koneella, jossa Tizen Studio on asennettu).
#
#   PALVELIN=https://deplex.example.org sh pakkaa.sh       tavallinen paketti (osoite on pakollinen)
#   sh pakkaa.sh koe http://10.20.0.118:8765    koepaketti: raportoi kyvyt, näppäimet ja näkymät annettuun osoitteeseen
#                                                  (raportointi sammuu itsestään 7 vrk:n kuluttua)
#
#   sh pakkaa.sh yleinen <versio> <tiedosto.wgt>  0.25.0: yleinen, allekirjoittamaton paketti julkaisuun. Palvelimen osoite
#                                                  kysytään televisiossa. Allekirjoitetaan asennettaessa (esim. Apps2Samsung).
#                                                  Ei tarvitse Tizen Studiota.
#
# Edellyttää Samsung-varmenneprofiilin (oletusnimi DeplexTV; luodaan Tizen Studion Certificate Managerissa).
# Varmenteen salasanaa ei kirjoiteta tähän eikä lokeihin; jos työkalu kysyy sitä, kirjoita se itse.
set -eu
TASSA=$(cd "$(dirname "$0")" && pwd)
if [ "${1:-}" = yleinen ]; then
  V=${2:?versio}; ULOS=${3:?tiedosto.wgt}
  printf '%s' "$V" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "versio muodossa 1.2.3"; exit 2; }
  T=$(mktemp -d)
  mkdir -p "$T/js" "$T/css"
  # Mikä tahansa https-palvelin: käyttäjä antaa osoitteen televisiossa (lataaja hyväksyy vain https:n).
  sed -e 's#<access origin="__PALVELIN__" subdomains="true"/>#<access origin="*" subdomains="true"/>#' \
      -e "s#version=\"[0-9.]*\" viewmodes#version=\"$V\" viewmodes#" "$TASSA/config.xml" > "$T/config.xml"
  grep -q 'origin="__PALVELIN__"' "$T/config.xml" && { echo "config.xml: __PALVELIN__ jäi"; exit 1; }
  cp "$TASSA/index.html" "$TASSA/icon.png" "$T/"
  printf "window.MEDIA_KYSY=true;\n" > "$T/js/osoite.js"
  : > "$T/js/koe.js"
  cp "$TASSA/css/app.css" "$T/css/"
  cp "$TASSA/js/app.js" "$TASSA/js/lataaja.js" "$T/js/"
  ULOS=$(cd "$(dirname "$ULOS")" && pwd)/$(basename "$ULOS")
  rm -f "$ULOS"
  (cd "$T" && find . -type f | sed 's#^\./##' | sort | TZ=UTC xargs touch -t 202601010000 && find . -type f | sed 's#^\./##' | sort | zip -q -X -D "$ULOS" -@)
  rm -rf "$T"
  echo "$ULOS"
  exit 0
fi
TIZEN=${TIZEN:-$HOME/tizen-studio/tools/ide/bin/tizen}
PROFIILI=${PROFIILI:-DeplexTV}
TYO=${TYO:-$TASSA/paketti}
PALVELIN=${PALVELIN:?anna palvelimen osoite: PALVELIN=https://deplex.example.org sh pakkaa.sh}
PALVELIN=${PALVELIN%/}
# J6: vain https. Sovellus hakee käyttöliittymänsä koodin palvelimelta ja ajaa sen, joten salaamaton
# yhteys antaisi kenelle tahansa verkon välissä olevalle mahdollisuuden ajaa omaa koodiaan televisiossa.
# Tarkka muoto estää myös sedin ja printf:n lainausmerkkien rikkomisen (osoite kirjoitetaan JS- ja XML-tiedostoon).
if ! printf '%s' "$PALVELIN" | grep -Eq '^https://[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:[0-9]{1,5})?(/[A-Za-z0-9._~/-]*)?$'; then
  echo "PALVELIN: anna https-osoite muodossa https://palvelin.example.org (http ei kelpaa: televisio ajaa palvelimelta haetun koodin)"
  exit 2
fi
mkdir -p "$TYO"
for f in "$TYO"/*.wgt; do [ -e "$f" ] && mv "$f" "$TYO/edellinen.wgt.vanha"; done
mkdir -p "$TYO/sis/js" "$TYO/sis/css"
sed "s#__PALVELIN__#$PALVELIN#g" "$TASSA/config.xml" > "$TYO/sis/config.xml"
cp "$TASSA/index.html" "$TASSA/icon.png" "$TYO/sis/"
printf "window.MEDIA_BASE='%s';\n" "$PALVELIN" > "$TYO/sis/js/osoite.js"
cp "$TASSA/css/app.css" "$TYO/sis/css/"
cp "$TASSA/js/app.js" "$TASSA/js/lataaja.js" "$TYO/sis/js/"
if [ "${1:-}" = koe ]; then
  [ -n "${2:-}" ] || { echo "koepaketti tarvitsee raportointiosoitteen"; exit 2; }
  printf '%s' "$2" | grep -Eq '^https?://[A-Za-z0-9.-]+(:[0-9]{1,5})?(/[A-Za-z0-9._~/-]*)?$' || { echo "raportointiosoite: http(s)://palvelin[:portti]"; exit 2; }
  # Koeraportointi sammuu itsestään 7 vuorokauden kuluttua paketoinnista, vaikka pakettia ei vaihdettaisi.
  LOPPUU=$(( ($(date +%s) + 7 * 86400) * 1000 ))
  printf "if (Date.now() < %s) window.MEDIA_KOE='%s';\n" "$LOPPUU" "$2" > "$TYO/sis/js/koe.js"
  # Koepaketti saa puhua myös lähiverkon raportointiosoitteelle; tavallinen paketti vain palvelimelle.
  sed 's#<access origin="__PALVELIN__" subdomains="true"/>#<access origin="*" subdomains="true"/>#' "$TASSA/config.xml" > "$TYO/sis/config.xml"
  echo "koepaketti: raportoi osoitteeseen $2"
else
  : > "$TYO/sis/js/koe.js"
fi
"$TIZEN" package -t wgt -s "$PROFIILI" -o "$TYO" -- "$TYO/sis"
ls -l "$TYO"/*.wgt
echo "Asennus televisioon:  $TIZEN install -n <tiedosto>.wgt -s 127.0.0.1:36101 -- $TYO"
