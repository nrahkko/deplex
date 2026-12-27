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
	/** 0.34.0: mpv toistaa sovelluksen omassa ikkunassa (Linux, libmpv). */
	upotus?: boolean;
	/** 0.40.0: soitinpaneeli, näytön esto, ilmoitukset ja ilmoitusalue (Linux). */
	jarjestelma?: boolean;
	/** 0.40.0: onko sovelluksella valikkorivi (Linuxilla ei: toiminnot Asetukset → Tämä laite → Työpöytä). */
	valikko?: boolean;
	/** 0.40.0: Flatpakina asennettu (päivitys Flatpakilla, ei sovelluksesta). */
	flatpak?: boolean;
}

/** 0.34.0: videon soitin työpöytäsovelluksessa. `upotettu` = mpv tässä ikkunassa, `mpv` = erillinen mpv-ikkuna,
 *  `selain` = sivun oma soitin (palvelin muuntaa raskaat tiedostot). */
export type Soitin = 'upotettu' | 'mpv' | 'selain';

export interface UpotusRaita {
	id: number;
	/** Raidan oma nimi tiedostossa, jos on (usein vain "Surround 5.1"). */
	nimi?: string | null;
	kieli?: string | null;
	koodekki?: string | null;
	kanavat?: number | null;
	pakotettu?: boolean;
	ulkoinen?: boolean;
	valittu: boolean;
}

export interface UpotusTila {
	kaynnissa: boolean;
	loppui: boolean;
	virhe?: string | null;
	aika: number;
	kesto: number;
	tauko: boolean;
	puskuroi: boolean;
	voimakkuus: number;
	mykistetty: boolean;
	aanet: UpotusRaita[];
	tekstit: UpotusRaita[];
}

export type UpotusKomento =
	| { laji: 'tauko'; arvo: boolean }
	| { laji: 'siirry'; arvo: number }
	| { laji: 'siirrySuhteellinen'; arvo: number }
	| { laji: 'aani'; arvo: number }
	| { laji: 'teksti'; arvo: number }
	| { laji: 'voimakkuus'; arvo: number }
	| { laji: 'mykistys'; arvo: boolean };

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
	/** 0.42.3: mpv:n tekstitysraita: numero tai "no". Puuttuu = mpv valitsee itse. Vanhempi sovellus ohittaa. */
	sid?: number | 'no';
	/** 0.34.0 (sisäinen toisto, sovellus ennen 0.42.3:a): valittava tekstitys `tekstitykset`-listasta; `eiTekstia` = ei tekstitystä. */
	teksti?: number;
	eiTekstia?: boolean;
	/** 0.40.0: soitinpaneeliin (MPRIS): toinen rivi, kansikuva (saman palvelimen osoite), seuraava jakso. */
	alaotsikko?: string;
	kuva?: string;
	seuraava?: boolean;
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

function tallennettu(): string | null {
	try {
		return localStorage.getItem(ASETUS);
	} catch {
		return null;
	}
}

/** 0.34.0: käytettävä soitin. `kysy` = ei valintaa vielä eikä sisäistä toistoa: toistosivu kysyy kerran.
 *  Selaimessa aina `selain`. */
export function kaytettavaSoitin(): Soitin | 'kysy' {
	const t = tyopoyta();
	if (!t || !invoke() || (!t.mpv && !t.upotus)) return 'selain';
	const v = tallennettu();
	if (v === 'selain') return 'selain';
	if (v === 'upotettu' && t.upotus) return 'upotettu';
	if (v === 'mpv' && t.mpv) return 'mpv';
	if (v === 'upotettu' && t.mpv) return 'mpv';
	if (t.upotus) return 'upotettu';
	return 'kysy';
}

/** Asetuksiin: valittu soitin (oletus näytetään valittuna, vaikka mitään ei ole tallennettu). */
export function valittuSoitin(): Soitin | null {
	const k = kaytettavaSoitin();
	return k === 'kysy' ? null : k;
}

/** Vanha nimi (0.22.0): toistetaanko erillisellä mpv:llä. */
export function mpvKaytossa(): boolean {
	return kaytettavaSoitin() === 'mpv';
}

export function asetaSoitin(soitin: Soitin): void {
	try {
		localStorage.setItem(ASETUS, soitin);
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

/** 0.34.0: toisto sovelluksen omassa ikkunassa (Linux). */
export async function toistaUpotettu(t: MpvToisto): Promise<void> {
	await komento<void>('upotus_toista', { toisto: t });
}

export async function upotusTila(): Promise<UpotusTila | null> {
	try {
		return await komento<UpotusTila>('upotus_tila');
	} catch {
		return null;
	}
}

export function upotusOhjaa(k: UpotusKomento): Promise<void> {
	return komento<void>('upotus_ohjaa', { komento: k }).catch(() => {});
}

export async function lopetaUpotus(): Promise<void> {
	const i = invoke();
	if (i) await i<void>('upotus_lopeta').catch(() => {});
}

/** 0.40.0: työpöydän palvelut (Linux-sovellus 0.40.0 tai uudempi). */
export function jarjestelma(): boolean {
	return tyopoyta()?.jarjestelma === true && !!invoke();
}

/** 0.40.0: soitinpaneelin "seuraava jakso" toiston aikana. */
export function mediaSeuraava(voi: boolean): void {
	if (jarjestelma()) komento<void>('media_seuraava', { voi }).catch(() => {});
}

/** 0.40.0: näyttö päällä (WebKitGTK:ssa ei ole Screen Wake Lockia). */
export function naytonEsto(paalla: boolean): void {
	if (jarjestelma()) komento<void>('nayton_esto', { paalla }).catch(() => {});
}

/** 0.40.0: työpöytäilmoitus (sovellus rajaa tahdin ja käyttäjä voi kytkeä ne pois). */
export function ilmoitaTyopoydalle(otsikko: string, teksti: string): void {
	if (jarjestelma()) komento<void>('ilmoita', { otsikko, teksti }).catch(() => {});
}

export interface TyopoytaAsetukset {
	ilmoitukset: boolean;
	taustalle: boolean;
	/** Näkyykö ilmoitusalue tällä työpöydällä. */
	ilmoitusalue: boolean;
}

export async function tyopoytaAsetukset(): Promise<TyopoytaAsetukset | null> {
	if (!jarjestelma()) return null;
	return komento<TyopoytaAsetukset>('tyopoyta_asetukset').catch(() => null);
}

export async function asetaTyopoytaAsetukset(a: TyopoytaAsetukset): Promise<TyopoytaAsetukset | null> {
	return komento<TyopoytaAsetukset>('tyopoyta_asetukset_aseta', { asetukset: a }).catch(() => null);
}

/** 0.40.0: sovelluksen oma toiminto (Linuxilla valikkorivin tilalla). */
export function sovellusToiminto(toiminto: 'vaihda' | 'lataukset' | 'tv' | 'koko' | 'lataa'): void {
	komento<void>('sovellus_toiminto', { toiminto }).catch(() => {});
}

export function ikkunaKoko(paalla: boolean): Promise<void> {
	return komento<void>('ikkuna_koko', { paalla }).catch(() => {});
}
