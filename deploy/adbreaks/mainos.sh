#!/bin/sh
# deplex-adbreaks (beta.46): tunnistaa mainoskatkot valmiista tallenteista comskipillä.
#
# - Tallenteet /tallenteet (vain luku), tulokset /mainokset/<avain>.edl. Avain = sha256(suhteellinen polku
#   + "\n" + koko tavuina), 32 ensimmäistä heksamerkkiä: sama laskenta kuin ytimen segmentit.rs:ssä, joten
#   tulos ei koskaan siirry toiselle tai muuttuneelle tiedostolle.
# - Vain tallenteet, joita ei ole muutettu MAINOS_VAKAA_MIN minuuttiin (tallennus päättynyt).
# - Epäonnistunut ajo kirjataan <avain>.virhe-tiedostoon ja yritetään uudelleen aikaisintaan 7 vrk päästä.
# - Tila /mainokset/tila.json: viimeisin kierros (terveystarkistus lukee sen iän).
set -u
IN=${MAINOS_TALLENTEET:-/tallenteet}
OUT=${MAINOS_TULOKSET:-/mainokset}
INI=${MAINOS_INI:-/etc/mainos/comskip.ini}
AWK=${MAINOS_AWK:-/usr/local/lib/mainos/logokatkot.awk}
VALI=${MAINOS_VALI_S:-1800}
VAKAA=${MAINOS_VAKAA_MIN:-15}
umask 022

loki() { printf '%s %s\n' "$(date '+%Y-%m-%dT%H:%M:%S')" "$*"; }

kierros() {
	ajettu=0; valmiit=0; virheet=0
	find "$IN" -type f \( -name '*.ts' -o -name '*.mkv' -o -name '*.mp4' \) -mmin +"$VAKAA" 2>/dev/null | sort > /tmp/lista
	while IFS= read -r f; do
		rel=${f#"$IN"/}
		koko=$(stat -c %s "$f") || continue
		k=$(printf '%s\n%s' "$rel" "$koko" | sha256sum | cut -c1-32)
		if [ -e "$OUT/$k.edl" ]; then valmiit=$((valmiit + 1)); continue; fi
		if [ -n "$(find "$OUT/$k.virhe" -mtime -7 2>/dev/null)" ]; then virheet=$((virheet + 1)); continue; fi
		t=$(mktemp -d /tmp/m.XXXXXX)
		alku=$(date +%s)
		loki "tunnistetaan $k ($koko t)"
		nice -n 19 comskip --ini="$INI" --output="$t" --output-filename=t "$f" > "$t/loki" 2>&1
		rc=$?
		kesto=$(( $(date +%s) - alku ))
		# comskip palauttaa 1, kun mainoksia löytyi, ja 0, kun ei; .edl kertoo onnistumisen.
		if [ -f "$t/t.edl" ]; then
			# Lopulliset katkot logon puuttumisesta (comskipin .edl tukena); jos ruututaulukkoa ei ole, comskipin oma.
			if [ -f "$t/t.csv" ] && awk -v EDL="$t/t.edl" -f "$AWK" "$t/t.csv" > "$t/lopullinen.edl" 2> "$t/awk.loki"; then
				lahde="logo"
			else
				cp "$t/t.edl" "$t/lopullinen.edl"; lahde="comskip"
			fi
			cp "$t/lopullinen.edl" "$OUT/$k.edl.uusi" && mv "$OUT/$k.edl.uusi" "$OUT/$k.edl"
			rm -f "$OUT/$k.virhe"
			loki "valmis $k: $(grep -c . "$OUT/$k.edl") katkoa ($lahde; comskip $(grep -c . "$t/t.edl")), $kesto s (rc $rc) $(cat "$t/awk.loki" 2>/dev/null)"
			ajettu=$((ajettu + 1))
		else
			tail -c 2000 "$t/loki" > "$OUT/$k.virhe"
			loki "VIRHE $k: rc $rc, $kesto s, ei .edl-tiedostoa"
			virheet=$((virheet + 1))
		fi
		rm -rf "$t"
	done < /tmp/lista
	printf '{"aika":"%s","tallenteita":%s,"ajettu":%s,"valmiita":%s,"virheita":%s}\n' \
		"$(date '+%Y-%m-%dT%H:%M:%S%z')" "$(wc -l < /tmp/lista)" "$ajettu" "$valmiit" "$virheet" > "$OUT/tila.json.uusi" \
		&& mv "$OUT/tila.json.uusi" "$OUT/tila.json"
}

loki "deplex-adbreaks käynnissä: $IN → $OUT, kierros $VALI s, vakaa $VAKAA min"
[ -d "$IN" ] && [ -w "$OUT" ] || { loki "VIRHE: $IN puuttuu tai $OUT ei ole kirjoitettava"; exit 1; }
if [ "${1:-}" = "kerran" ]; then kierros; exit 0; fi
while :; do
	kierros
	sleep "$VALI"
done
