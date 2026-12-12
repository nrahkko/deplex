/** 0.22.0: Deplex-työpöytäsovellus (Tauri, desktop/). Sovellus avaa palvelimen oman käyttöliittymän ikkunaansa ja
 *  lisää sivulle `window.deplexTyopoyta`-olion. Videot toistetaan silloin mpv:llä, joka toistaa tiedoston sellaisenaan
 *  (HEVC, Dolby Vision, TrueHD, kaikki tekstitykset). Sovellus hyväksyy komennot vain omalta palvelimeltaan ja vain
 *  saman palvelimen osoitteille. Selaimessa mikään tästä ei ole käytössä. */

export interface Tyopoyta {
	versio: string;
	mpv: boolean;
	/** 0.29.0: sovellus tekee offline-lataukset omaan kansioonsa (vanhemmissa sovelluksissa puuttuu). */
	lataukset?: boolean;
	/** 0.31.0: sovellus osaa päivittää itsensä käyttäjän pyynnöstä. */
	paivitys?: boolean;
}

export interface MpvTila {
	kaynnissa: boolean;
	aika: number;
	kesto: number;
	tauko: boolean;
	/** Viimeisin virhe (esim. mpv puuttuu tai toisto ei alkanut). */
	virhe?: string | null;
}

export interface MpvToisto {
	url: string;
	otsikko: string;
	alku: number;
	/** mpv:n ääniraidan numero (1 = tiedoston ensimmäinen ääniraita). */
	aid?: number;
	/** Erilliset tekstitystiedostot (saman palvelimen osoitteet). */
	tekstitykset: string[];
}

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

const ASETUS = 'deplex.tyopoyta.mpv';

export function tyopoyta(): Tyopoyta | null {
	if (typeof window === 'undefined') return null;
	const t = (window as unknown as { deplexTyopoyta?: Tyopoyta }).deplexTyopoyta;
	return t && typeof t.versio === 'string' ? t : null;
}

function invoke(): Invoke | null {
	const i = (window as unknown as { __TAURI_INTERNALS__?: { invoke?: Invoke } }).__TAURI_INTERNALS__;
	return i?.invoke ? i.invoke.bind(i) : null;
}

/** Toistetaanko videot mpv:llä: työpöytäsovellus, mpv asennettuna, eikä käyttäjä ole valinnut selaimen soitinta. */
export function mpvKaytossa(): boolean {
	const t = tyopoyta();
	if (!t?.mpv || !invoke()) return false;
	try {
		return localStorage.getItem(ASETUS) !== 'selain';
	} catch {
		return true;
	}
}

export function asetaSoitin(soitin: 'mpv' | 'selain'): void {
	try {
		if (soitin === 'mpv') localStorage.removeItem(ASETUS);
		else localStorage.setItem(ASETUS, 'selain');
	} catch {
		/* asetus pätee tämän sivulatauksen ajan */
	}
}

/** Muuttaa ytimen antaman (suhteellisen) osoitteen absoluuttiseksi tämän palvelimen osoitteeksi. */
export function absoluuttinen(url: string): string {
	return new URL(url, window.location.origin).toString();
}

export async function toistaMpv(t: MpvToisto): Promise<void> {
	const i = invoke();
	if (!i) throw new Error('työpöytäsovellus puuttuu');
	await i<void>('mpv_toista', { toisto: t });
}

export async function mpvTila(): Promise<MpvTila | null> {
	const i = invoke();
	if (!i) return null;
	try {
		return await i<MpvTila>('mpv_tila');
	} catch {
		return null;
	}
}

export async function lopetaMpv(): Promise<void> {
	const i = invoke();
	if (i) await i<void>('mpv_lopeta').catch(() => {});
}

/** 0.29.0: tekeekö työpöytäsovellus offline-lataukset itse (sovellus 0.29.0 tai uudempi). */
export function sovelluksenLataukset(): boolean {
	return tyopoyta()?.lataukset === true && !!invoke();
}

/** 0.29.0: sovelluksen komento (lataukset). Heittää, jos sovellusta ei ole. */
export async function komento<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	const i = invoke();
	if (!i) throw new Error('työpöytäsovellus puuttuu');
	return i<T>(cmd, args);
}
