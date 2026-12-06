// beta.69: Live-näkymän kaavioiden apufunktiot (LiveKaavio.svelte, LiveAdmin.svelte). Puhtaita funktioita,
// jotta asteikot ja aika-akselit voi testata ilman selainta.
import { dateLocale } from './i18n';

/** Y-akselin yläraja ja välin pituus siisteinä lukuina (1, 2, 2,5, 5 × 10^n; kokonaisluvuilla ei 2,5:tä). */
export function siisti(max: number, kokonais = false): { yla: number; askel: number } {
	if (!(max > 0)) return kokonais ? { yla: 2, askel: 1 } : { yla: 1, askel: 0.5 };
	const raaka = max / 3;
	const pot = 10 ** Math.floor(Math.log10(raaka));
	const kertoimet = kokonais ? [1, 2, 5, 10] : [1, 2, 2.5, 5, 10];
	let askel = kertoimet.map((k) => k * pot).find((s) => s >= raaka - 1e-9) ?? 10 * pot;
	if (kokonais) askel = Math.max(1, Math.ceil(askel));
	let yla = Math.max(askel, Math.ceil(max / askel - 1e-9) * askel);
	// Pienet lukumäärät (1–4 toistoa): väliä yläreunaan, jottei viiva kulje ylimmän ruudukkoviivan päällä.
	if (kokonais && max <= 4 && yla - max < 1e-9) yla += askel;
	return { yla, askel };
}

/** Akselin luvut: täysinä alle 10 000, siitä tiiviinä (10 t. / 10K). */
export function akseliLuku(v: number): string {
	if (Math.abs(v) >= 10_000) return new Intl.NumberFormat(dateLocale, { notation: 'compact', maximumFractionDigits: 1 }).format(v);
	return v.toLocaleString(dateLocale, { maximumFractionDigits: 2 });
}

/** Datavirta kbit/s → Mbit/s tekstinä ilman yksikköä (pieni mutta nollaa suurempi näkyy "< 0,1"). */
export function mbit(kbps: number): string {
	if (kbps <= 0) return '0';
	const m = kbps / 1000;
	if (m < 0.1) return `< ${(0.1).toLocaleString(dateLocale)}`;
	return m.toLocaleString(dateLocale, { maximumFractionDigits: m < 10 ? 1 : 0 });
}

/** Tavut SI-yksiköin (GB = 10^9 tavua). */
export function tavut(n: number): string {
	const y: [number, string, number][] = [
		[1e12, 'TB', 2],
		[1e9, 'GB', 1],
		[1e6, 'MB', 0],
		[1e3, 'kB', 0]
	];
	for (const [raja, yks, des] of y) {
		if (n >= raja) return `${(n / raja).toLocaleString(dateLocale, { maximumFractionDigits: des })} ${yks}`;
	}
	return `${Math.max(0, Math.round(n))} B`;
}

/** Tavuakselin yksikkö suurimman arvon mukaan: koko akseli samassa yksikössä. */
export function tavuAsteikko(max: number): { jakaja: number; yksikko: string } {
	if (max >= 1e12) return { jakaja: 1e12, yksikko: 'TB' };
	if (max >= 1e9) return { jakaja: 1e9, yksikko: 'GB' };
	if (max >= 1e6) return { jakaja: 1e6, yksikko: 'MB' };
	return { jakaja: 1e3, yksikko: 'kB' };
}

export type Tikki = { x: number; teksti: string };

const muoto = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(dateLocale, o);

/** Paikallisen vuorokauden alku (unix s). */
function keskiyo(t: number): Date {
	const d = new Date(t * 1000);
	d.setHours(0, 0, 0, 0);
	return d;
}

/**
 * Aika-akselin merkit paikallisessa ajassa: minuutit, tunnit, päivät, viikot tai kuukaudet välin pituuden mukaan.
 * `enintaan` = montako merkkiä mahtuu (leveys / ~64 px).
 */
export function aikaTikit(alku: number, loppu: number, enintaan: number): Tikki[] {
	const vali = loppu - alku;
	const tikit: Tikki[] = [];
	if (!(vali > 0) || enintaan < 2) return tikit;
	const klo = muoto({ hour: '2-digit', minute: '2-digit' });
	if (vali <= 3 * 3600) {
		const askel = [300, 600, 900, 1800, 3600].find((s) => vali / s <= enintaan) ?? 3600;
		for (let t = Math.ceil(alku / askel) * askel; t <= loppu; t += askel) tikit.push({ x: t, teksti: klo.format(t * 1000) });
		return tikit;
	}
	if (vali <= 2 * 86400) {
		const askel = [1, 2, 3, 6, 12].find((h) => vali / (h * 3600) <= enintaan) ?? 12;
		const d = new Date(alku * 1000);
		d.setMinutes(0, 0, 0);
		for (let i = 0; i < 26 && (d.getTime() / 1000 < alku || d.getHours() % askel !== 0); i++) d.setHours(d.getHours() + 1);
		for (; d.getTime() / 1000 <= loppu; d.setHours(d.getHours() + askel)) tikit.push({ x: d.getTime() / 1000, teksti: klo.format(d) });
		return tikit;
	}
	if (vali <= 45 * 86400) {
		const askel = [1, 2, 3, 7, 14].find((p) => vali / (p * 86400) <= enintaan) ?? 14;
		const d = keskiyo(alku);
		if (d.getTime() / 1000 < alku) d.setDate(d.getDate() + 1);
		// Viikon välein maanantaisin; muuten peräkkäiset päivät ensimmäisestä keskiyöstä.
		if (askel >= 7) while (d.getDay() !== 1) d.setDate(d.getDate() + 1);
		const f = askel === 1 && vali <= 8 * 86400 ? muoto({ weekday: 'short', day: 'numeric', month: 'numeric' }) : muoto({ day: 'numeric', month: 'numeric' });
		for (; d.getTime() / 1000 <= loppu; d.setDate(d.getDate() + askel)) tikit.push({ x: d.getTime() / 1000, teksti: f.format(d) });
		return tikit;
	}
	const askel = [1, 2, 3, 6].find((k) => vali / (k * 30.4 * 86400) <= enintaan) ?? 6;
	const d = keskiyo(alku);
	d.setDate(1);
	if (d.getTime() / 1000 < alku) d.setMonth(d.getMonth() + 1);
	while (d.getMonth() % askel !== 0) d.setMonth(d.getMonth() + 1);
	const kk = muoto({ month: 'short' });
	const kkv = muoto({ month: 'short', year: 'numeric' });
	for (; d.getTime() / 1000 <= loppu; d.setMonth(d.getMonth() + askel))
		tikit.push({ x: d.getTime() / 1000, teksti: (d.getMonth() === 0 ? kkv : kk).format(d) });
	return tikit;
}

/** Lähimmän x-arvon indeksi järjestetystä taulukosta (binäärihaku). */
export function lahin(xs: number[], x: number): number {
	if (!xs.length) return -1;
	let a = 0;
	let b = xs.length - 1;
	while (b - a > 1) {
		const m = (a + b) >> 1;
		if (xs[m] <= x) a = m;
		else b = m;
	}
	return Math.abs(xs[a] - x) <= Math.abs(xs[b] - x) ? a : b;
}

/** Ylempien kaistojen kumulatiiviset summat (pinottu kaavio): `kertymat[k][i]` = sarjat 0..k pisteessä i. */
export function kertymat(arvot: (number | null)[][]): (number | null)[][] {
	const tulos: (number | null)[][] = [];
	arvot.forEach((sarja, k) => {
		tulos.push(sarja.map((v, i) => (v === null ? null : v + (k ? (tulos[k - 1][i] ?? 0) : 0))));
	});
	return tulos;
}

/** Kaavion sarja: nimi (selite, tooltip, taulukko), väripaikka ja arvot (null = ei tietoa → katko). */
export type Sarja = { nimi: string; vari: 'a' | 'b'; arvot: (number | null)[] };
