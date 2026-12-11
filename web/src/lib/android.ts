/** 0.23.0: Deplex-puhelinsovellus (Android-hybridi, mobile/). Sovellus näyttää palvelimen oman käyttöliittymän
 *  WebView'ssa ja lisää sivulle `window.deplexAndroid`-olion vain palvelimen omalle alkuperälle
 *  (WebViewCompat.addWebMessageListener). Video, suora TV, musiikki taustalla ja lataukset avautuvat sovelluksen
 *  omissa natiiveissa näkymissä; profiilin valinta ja uloskirjautuminen kulkevat sovelluksen kautta, jotta sovelluksen ja
 *  sivun istunnot pysyvät samalla profiililla. Selaimessa mikään tästä ei ole käytössä. */

interface Silta {
	postMessage(viesti: string): void;
}

export type AndroidViesti =
	| { t: 'toista'; id: string; alku: number; aani?: number; teksti?: number }
	| { t: 'kanava'; id: string; nimi: string }
	| { t: 'musiikki'; kappaleet: unknown[]; alku: number }
	| { t: 'lataa'; id: string }
	| { t: 'profiilit' }
	/** Sivun istunto puuttuu tai vanheni: sovellus avaa uuden laitteen istunnosta. */
	| { t: 'istunto' }
	| { t: 'ulos' }
	| { t: 'asetukset' }
	| { t: 'lataukset' };

function silta(): Silta | null {
	if (typeof window === 'undefined') return null;
	const s = (window as unknown as { deplexAndroid?: Silta }).deplexAndroid;
	return s && typeof s.postMessage === 'function' ? s : null;
}

/** Ollaanko puhelinsovelluksessa. */
export function android(): boolean {
	return silta() !== null;
}

/** Lähettää viestin sovellukselle. Palauttaa false selaimessa (kutsuja jatkaa tavallisesti). */
export function androidille(v: AndroidViesti): boolean {
	const s = silta();
	if (!s) return false;
	s.postMessage(JSON.stringify(v));
	return true;
}

/** Natiivi näkymä avattiin: sivu palaa edelliseen näkymään (tai kohteen sivulle, jos historiaa ei ole). */
export function palaaSivulta(varalla: string): void {
	if (history.length > 1) history.back();
	else location.replace(varalla);
}
