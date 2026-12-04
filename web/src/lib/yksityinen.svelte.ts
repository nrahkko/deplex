// 0.9.0: yksityinen tila (yksityiset kirjastot). Päällä ollessa jokainen rajapintapyyntö kulkee profiilin yksityisten
// kirjastojen Jellyfin-käyttäjällä (otsake X-Deplex-Yksityinen), ja koko sovellus näyttää vain ne. Tieto on
// välilehden muistissa (sessionStorage): uusi välilehti ja profiilin vaihto alkavat tavallisesta näkymästä.
const AVAIN = 'deplex-yksityinen';

function lue(): boolean {
	try {
		return typeof sessionStorage !== 'undefined' && sessionStorage.getItem(AVAIN) === '1';
	} catch {
		return false;
	}
}

export const yksityinen = $state({ paalla: lue() });

export function asetaYksityinen(on: boolean): void {
	yksityinen.paalla = on;
	try {
		if (on) sessionStorage.setItem(AVAIN, '1');
		else sessionStorage.removeItem(AVAIN);
	} catch {
		/* yksityinen selaustila: muistissa riittää */
	}
}

/** Vaihto tilasta toiseen: koko sovellus ladataan uudelleen, jotta välimuistit (rivit, kirjastot) eivät sekoitu. */
export function vaihdaYksityinen(on: boolean): void {
	asetaYksityinen(on);
	location.href = '/';
}
