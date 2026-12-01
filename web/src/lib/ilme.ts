// beta.45 (päätös 7.11.2026, P-ILME A): profiilin ulkoasu juurielementille.
//
// - `data-theme`: Yö / Kaamos / Ruska / Valo / Oma ja beta.47:n kuvateemat (app.css, tools/teemat/maisemat.py)
// - `data-savy`: tumma / vaalea — komponentit, joilla on vaalealle pohjalle omat sävynsä, katsovat tätä eivätkä
//   teeman nimeä (Valo ja vaalea Oma käyttäytyvät samoin)
// - `data-ilme-koko` ja `data-ilme-tiheys`: tekstin koko ja korttien tiheys kaikissa teemoissa
// - Oma teema: korostusväri CSS-muuttujiin. Väri säädetään tarvittaessa tummemmaksi tai vaaleammaksi, kunnes sen
//   kontrasti pohjaa vasten on vähintään 4,5:1 (WCAG AA), jotta linkit, valinnat ja kohdistusrengas näkyvät.
import type { Appearance, Theme } from './types';

export const OLETUS: Appearance = { accent: '#e0bc68', base: 'dark', textSize: 'normal', density: 'comfortable' };

/** Valmiit korostusvärit (käyttäjä voi valita myös vapaasti). Nimet käännöksissä `settings.accents`. */
export const KOROSTUKSET = [
	['aurinko', '#e0bc68'],
	['ruska', '#f08a4b'],
	['puolukka', '#e05565'],
	['kanerva', '#b07cd8'],
	['kaamos', '#f2a7c3'],
	['revontuli', '#3fc7a0'],
	['jaa', '#5bb8e0'],
	['gakti', '#2c6fb5']
] as const;

export type KorostusNimi = (typeof KOROSTUKSET)[number][0];

/** Pohjien taustat (sama kuin app.css:n Yö ja Valo). */
const TUMMA_TAUSTA = '#070c16';
const VAALEA_TAUSTA = '#eef2f6';

type Rgb = [number, number, number];

export function hexRgb(hex: string): Rgb | null {
	const m = /^#([0-9a-f]{6})$/i.exec(hex.trim());
	if (!m) return null;
	const n = parseInt(m[1], 16);
	return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbHex([r, g, b]: Rgb): string {
	return '#' + [r, g, b].map((x) => Math.round(Math.min(255, Math.max(0, x))).toString(16).padStart(2, '0')).join('');
}

function luminanssi([r, g, b]: Rgb): number {
	const k = (c: number) => {
		const s = c / 255;
		return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
	};
	return 0.2126 * k(r) + 0.7152 * k(g) + 0.0722 * k(b);
}

export function kontrasti(a: Rgb, b: Rgb): number {
	const [x, y] = [luminanssi(a), luminanssi(b)].sort((p, q) => q - p);
	return (x + 0.05) / (y + 0.05);
}

function sekoita(a: Rgb, b: Rgb, t: number): Rgb {
	return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}

/** Korostusväri, jolla on vähintään `tavoite`-kontrasti taustaa vasten (vaalennus tummalla, tummennus vaalealla). */
export function luettavaKorostus(hex: string, vaalea: boolean, tavoite = 4.5): string {
	const c = hexRgb(hex) ?? hexRgb(OLETUS.accent)!;
	const tausta = hexRgb(vaalea ? VAALEA_TAUSTA : TUMMA_TAUSTA)!;
	const kohde: Rgb = vaalea ? [0, 0, 0] : [255, 255, 255];
	if (kontrasti(c, tausta) >= tavoite) return rgbHex(c);
	for (let t = 0.05; t <= 1; t += 0.05) {
		const s = sekoita(c, kohde, t);
		if (kontrasti(s, tausta) >= tavoite) return rgbHex(s);
	}
	return rgbHex(kohde);
}

/** Korostuksen päällä oleva teksti: musta tai valkoinen sen mukaan, kumpi erottuu paremmin. */
export function korostuksenMuste(hex: string): string {
	const c = hexRgb(hex) ?? [0, 0, 0];
	return kontrasti(c, [0, 0, 0]) >= kontrasti(c, [255, 255, 255]) ? '#14100a' : '#ffffff';
}

const OMAT_MUUTTUJAT = ['--sun', '--sun-ink', '--sun-soft'];
let jarjestelma: MediaQueryList | null = null;
let kuuntelija: (() => void) | null = null;
let viimeisin: { theme: string; ilme: Appearance } = { theme: 'yo', ilme: OLETUS };

/** beta.47: vaaleat valmisteemat (Valo ja kuvateemoista Porotie ja Tundra). */
export const VAALEAT_TEEMAT: readonly string[] = ['valo', 'porotie', 'tundra'];

function vaaleaPohja(theme: string, ilme: Appearance): boolean {
	if (VAALEAT_TEEMAT.includes(theme)) return true;
	if (theme !== 'oma') return false;
	if (ilme.base === 'light') return true;
	if (ilme.base === 'system') return typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: light)').matches;
	return false;
}

/** Asettaa teeman ja ulkoasun juurielementille. Kutsutaan profiilin vaihtuessa ja asetusta muutettaessa. */
export function kayta(theme: Theme | string, ilme: Appearance = OLETUS): void {
	viimeisin = { theme, ilme };
	const root = document.documentElement;
	const vaalea = vaaleaPohja(theme, ilme);
	root.dataset.theme = theme;
	root.dataset.savy = vaalea ? 'vaalea' : 'tumma';
	root.dataset.ilmeKoko = ilme.textSize;
	root.dataset.ilmeTiheys = ilme.density;
	if (theme === 'oma') {
		const sun = luettavaKorostus(ilme.accent, vaalea);
		const rgb = hexRgb(sun)!;
		root.style.setProperty('--sun', sun);
		root.style.setProperty('--sun-ink', korostuksenMuste(sun));
		root.style.setProperty('--sun-soft', `rgb(${rgb.join(' ')} / ${vaalea ? 0.12 : 0.16})`);
	} else {
		for (const v of OMAT_MUUTTUJAT) root.style.removeProperty(v);
	}
	// "Laitteen mukaan": seurataan järjestelmän vaihtoa (esim. iltaisin tummaksi) ilman uudelleenlatausta.
	const seuraa = theme === 'oma' && ilme.base === 'system' && typeof matchMedia === 'function';
	if (seuraa && !kuuntelija) {
		jarjestelma = matchMedia('(prefers-color-scheme: light)');
		kuuntelija = () => kayta(viimeisin.theme, viimeisin.ilme);
		jarjestelma.addEventListener('change', kuuntelija);
	} else if (!seuraa && kuuntelija && jarjestelma) {
		jarjestelma.removeEventListener('change', kuuntelija);
		kuuntelija = null;
		jarjestelma = null;
	}
	const meta = document.querySelector('meta[name="theme-color"]');
	const bg = getComputedStyle(root).getPropertyValue('--night-0').trim();
	if (meta && bg) meta.setAttribute('content', bg);
}
