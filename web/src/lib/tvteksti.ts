/**
 * beta.64: antennikanavan tekstitysvalinta (kuvaan piirretty tekstitys, ks. deplex-teksti).
 * Valinta muistetaan profiilikohtaisesti tällä laitteella. Oletus on päällä, kuten televisiossa:
 * käännöstekstitys näkyy vain vieraskielisessä ohjelmassa.
 */
const avain = (profiili: string) => `media.tvteksti.${profiili}`;

export function haluaaTekstityksen(profiili: string | undefined): boolean {
	if (!profiili) return true;
	try {
		return localStorage.getItem(avain(profiili)) !== '0';
	} catch {
		return true;
	}
}

export function muistaTekstitys(profiili: string | undefined, paalla: boolean): void {
	if (!profiili) return;
	try {
		localStorage.setItem(avain(profiili), paalla ? '1' : '0');
	} catch {
		/* yksityinen selaus: valinta koskee vain tätä katselua */
	}
}
