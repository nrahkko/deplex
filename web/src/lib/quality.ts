/** Toiston laatuvalinta (beta.14). Tallennetaan tälle laitteelle; ydin päättää rajan.
 *  beta.33: erikseen kotona ja kodin ulkopuolella (Asetukset → Mediasoitin); ydin valitsee
 *  sijainnin mukaan. Vanha yhteinen valinta (`media.laatu`) on molempien oletus. */
export type Quality = 'auto' | 'original' | '1080p' | '720p' | '480p';
export type Paikka = 'koti' | 'ulkona';

export const QUALITIES: readonly Quality[] = ['auto', 'original', '1080p', '720p', '480p'];

const KEY = 'media.laatu';

function read(key: string): Quality | null {
	try {
		const v = localStorage.getItem(key);
		if (v && (QUALITIES as readonly string[]).includes(v)) return v as Quality;
	} catch {
		// Yksityinen ikkuna tai estetty tallennus: automaattinen.
	}
	return null;
}

function write(key: string, q: Quality): void {
	try {
		if (q === 'auto') localStorage.removeItem(key);
		else localStorage.setItem(key, q);
	} catch {
		// Valinta pätee silloin vain tämän toiston ajan.
	}
}

export function getQuality(paikka?: Paikka): Quality {
	return (paikka ? read(`${KEY}.${paikka}`) : null) ?? read(KEY) ?? 'auto';
}

export function setQuality(q: Quality, paikka?: Paikka): void {
	if (!paikka) return write(KEY, q);
	// Vanha yhteinen valinta siirretään toiselle paikalle, jotta "automaattinen" ei jää sen alle.
	const vanha = read(KEY);
	if (vanha) {
		const toinen: Paikka = paikka === 'koti' ? 'ulkona' : 'koti';
		if (!read(`${KEY}.${toinen}`)) write(`${KEY}.${toinen}`, vanha);
		write(KEY, 'auto');
	}
	write(`${KEY}.${paikka}`, q);
}
