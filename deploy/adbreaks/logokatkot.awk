# deplex-adbreaks: mainoskatkot kanavalogon puuttumisesta comskipin ruututaulukosta (output_framearray).
#
# Mittaus 7.11.2026 (elokuva kaupallisella kanavalla): comskipin oma luokittelu löysi vain noin kolmanneksen mainoksista, mutta sen
# logontunnistus osui jokaiseen katkoon. Sääntö: sekunti on "ilman logoa", kun logo näkyy alle LOGO_RAJA osassa
# ruuduista 9 sekunnin liukuvassa keskiarvossa; ilman logoa olevat jaksot yhdistetään, kun väli on alle YHDISTA s,
# ja jaksot, joiden pituus on MIN_S…MAX_S s, ovat mainoksia. Jos logo näkyy alle LOGO_KATTAVUUS osassa koko
# tallenteesta, logoa ei tunnistettu luotettavasti eikä mitään merkitä (parempi olla ohittamatta kuin ohittaa ohjelmaa).
#
# Lisäksi logo voi "kadota" elokuvan sisällä hyvin tummissa tai vaaleissa kohtauksissa (läpikuultava logo). Siksi
# jakso hyväksytään vain, jos se osuu comskipin omaan mainoskatkoon (EDL, comskip oli tarkka muttei kattava) TAI on
# vähintään VARMA_S s pitkä. Mittauksessa väärät jaksot olivat ≤ 134 s ja aidot katkot ≥ 320 s.
# Kanava piilottaa logon jo 5–40 s ennen katkoa (elokuvan viimeisen kohtauksen aikana). Alku siirretään siksi
# ensimmäiseen mustaan ruutuun jakson ALKU_HAKU ensimmäisen sekunnin sisällä (katkon raja), jos sellainen on.
# Syöte: comskipin <nimi>.csv, -v EDL=<comskipin .edl>. Tuloste: EDL-rivit "alku loppu 3" sekunteina.
BEGIN {
	FS = ","
	if (FPS == "") FPS = 25
	if (LOGO_RAJA == "") LOGO_RAJA = 0.25
	if (YHDISTA == "") YHDISTA = 15
	if (MIN_S == "") MIN_S = 30
	if (MAX_S == "") MAX_S = 900
	if (LOGO_KATTAVUUS == "") LOGO_KATTAVUUS = 0.4
	if (VARMA_S == "") VARMA_S = 240
	if (ALKU_HAKU == "") ALKU_HAKU = 60
	fc = 0; lc = 0; ck = 0
	if (EDL != "") while ((getline r < EDL) > 0) { split(r, x, /[ \t]+/); if (x[2] > x[1]) { ck++; ca[ck] = x[1] + 0; cb[ck] = x[2] + 0 } }
}
NR == 1 || $1 ~ /[a-zA-Z]/ {
	for (i = 1; i <= NF; i++) { h = $i; gsub(/ /, "", h); if (h == "frame") fc = i; if (h == "logo") lc = i; if (h == "isblack") bc = i }
	next
}
fc && lc {
	f = $fc + 0; s = int(f / FPS)
	n[s]++; if ($lc + 0 > 0) l[s]++
	if (s > maxs) maxs = s
	kaikki++; if ($lc + 0 > 0) logoja++
	if (bc && $bc + 0 > 0 && f / FPS - viim_musta > 1) { nm++; musta[nm] = f / FPS; viim_musta = f / FPS }
}
END {
	if (!fc || !lc || kaikki == 0) { print "logokatkot: ei ruututaulukkoa" > "/dev/stderr"; exit 1 }
	kattavuus = logoja / kaikki
	if (kattavuus < LOGO_KATTAVUUS) { printf "logokatkot: logo vain %.2f ruuduista, ei merkintöjä\n", kattavuus > "/dev/stderr"; exit 0 }
	for (s = 0; s <= maxs; s++) {
		sum = 0; cnt = 0
		for (k = s - 4; k <= s + 4; k++) if (k >= 0 && k <= maxs && n[k] > 0) { sum += l[k] / n[k]; cnt++ }
		ilman[s] = (cnt > 0 && sum / cnt < LOGO_RAJA) ? 1 : 0
	}
	m = 0; s = 0
	while (s <= maxs) {
		if (!ilman[s]) { s++; continue }
		a = s; while (s <= maxs && ilman[s]) s++
		if (m > 0 && a - b[m] < YHDISTA) b[m] = s
		else { m++; a_[m] = a; b[m] = s }
	}
	hyv = 0
	for (i = 1; i <= m; i++) {
		pit = b[i] - a_[i]
		if (pit < MIN_S || pit > MAX_S) continue
		tuki = 0
		for (j = 1; j <= ck; j++) if (ca[j] < b[i] && cb[j] > a_[i]) tuki = 1
		if (!(tuki || pit >= VARMA_S)) continue
		alku = a_[i]
		for (j = 1; j <= nm; j++) if (musta[j] >= a_[i] && musta[j] <= a_[i] + ALKU_HAKU) { alku = musta[j]; break }
		printf "%.2f\t%.2f\t3\n", alku, b[i]; hyv++
	}
	printf "logokatkot: logo %.2f ruuduista, %d jaksoa ilman logoa, %d katkoa (comskip %d)\n", kattavuus, m, hyv, ck > "/dev/stderr"
}
