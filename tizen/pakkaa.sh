#!/bin/sh
# Paketoi Media kevyt -sovelluksen Samsung-televisiolle (ajetaan Macilla, jossa Tizen Studio on asennettu).
#
#   sh pakkaa.sh                      tavallinen paketti
#   sh pakkaa.sh koe http://10.20.0.118:8765    koepaketti: raportoi kyvyt, näppäimet ja näkymät annettuun osoitteeseen
#                                                  (raportointi sammuu itsestään 7 vrk:n kuluttua)
#
# Edellyttää Samsung-varmenneprofiilin (oletusnimi MediaTV; Aino luo sen Certificate Managerissa).
# Varmenteen salasanaa ei kirjoiteta tähän eikä lokeihin; jos työkalu kysyy sitä, Aino kirjoittaa sen itse.
set -eu
TASSA=$(cd "$(dirname "$0")" && pwd)
TIZEN=${TIZEN:-$HOME/tizen-studio/tools/ide/bin/tizen}
PROFIILI=${PROFIILI:-MediaTV}
TYO=${TYO:-$HOME/ceavzil/tizen/paketti}
mkdir -p "$TYO"
for f in "$TYO"/*.wgt; do [ -e "$f" ] && mv "$f" "$TYO/edellinen.wgt.vanha"; done
mkdir -p "$TYO/sis/js" "$TYO/sis/css"
cp "$TASSA/config.xml" "$TASSA/index.html" "$TASSA/icon.png" "$TYO/sis/"
cp "$TASSA/css/app.css" "$TYO/sis/css/"
cp "$TASSA/js/app.js" "$TASSA/js/lataaja.js" "$TYO/sis/js/"
if [ "${1:-}" = koe ]; then
  [ -n "${2:-}" ] || { echo "koepaketti tarvitsee raportointiosoitteen"; exit 2; }
  # Koeraportointi sammuu itsestään 7 vuorokauden kuluttua paketoinnista, vaikka pakettia ei vaihdettaisi.
  LOPPUU=$(( ($(date +%s) + 7 * 86400) * 1000 ))
  printf "if (Date.now() < %s) window.MEDIA_KOE='%s';\n" "$LOPPUU" "$2" > "$TYO/sis/js/koe.js"
  # Koepaketti saa puhua myös lähiverkon raportointiosoitteelle; tavallinen paketti vain Medialle.
  sed 's#<access origin="https://media.example.org" subdomains="true"/>#<access origin="*" subdomains="true"/>#' "$TASSA/config.xml" > "$TYO/sis/config.xml"
  echo "koepaketti: raportoi osoitteeseen $2"
else
  : > "$TYO/sis/js/koe.js"
fi
"$TIZEN" package -t wgt -s "$PROFIILI" -o "$TYO" -- "$TYO/sis"
ls -l "$TYO"/*.wgt
echo "Asennus televisioon:  $TIZEN install -n <tiedosto>.wgt -s 127.0.0.1:36101 -- $TYO"
