// 0.37.0: ulkoasut (skinit). Deplex on oletus (nykyinen ulkoasu ja sen teemat); neljä valmista ulkoasua muuttavat
// värit ja asettelun, ja ylläpitäjä voi asentaa omia ulkoasupaketteja (manifest.json + CSS, ei JavaScriptiä).
//
// Juurielementin attribuutit (myös ulkoasupakettien CSS voi käyttää näitä, ks. docs/skins.md):
// - `data-ulkoasu`: ulkoasun tunniste
// - `data-nav`: yla | sivu (sivupalkki leveällä näytöllä)
// - `data-nosto`: koko | kehys | ei (etusivun nostokuva)
// - `data-kortit`: pysty | vaaka (rivien kortit)
// - `data-otsikkofontti`: oletus | sans
// Värit menevät CSS-muuttujiin (--night-0 … --sun), joita koko käyttöliittymä käyttää.

export type Nav = 'yla' | 'sivu';
export type Nosto = 'koko' | 'kehys' | 'ei';
export type Kortit = 'pysty' | 'vaaka';
export type Teksti = string | Record<string, string>;

export interface Asettelu {
	navigaatio: Nav;
	nosto: Nosto;
	kortit: Kortit;
	otsikkofontti: 'oletus' | 'sans';
	pyoristys: number | null;
	kirjastoruudut: boolean;
}

export interface UlkoasuManifest {
	id: string;
	nimi: Teksti;
	kuvaus?: Teksti | null;
	tekija?: Teksti | null;
	versio?: string | null;
	pohja: 'tumma' | 'vaalea';
	varit: Partial<Record<Vari, string>>;
	asettelu: Asettelu;
	css?: string | null;
	tiedostot?: string[];
	/** Sisäänrakennettu (ei poistettavissa). */
	oma?: boolean;
}

export type Vari =
	| 'tausta'
	| 'pinta'
	| 'pinta2'
	| 'pinta3'
	| 'viiva'
	| 'teksti'
	| 'teksti2'
	| 'himmea'
	| 'korostus'
	| 'korostusteksti'
	| 'vaara';

const MUUTTUJAT: Record<Vari, string> = {
	tausta: '--night-0',
	pinta: '--night-1',
	pinta2: '--night-2',
	pinta3: '--night-3',
	viiva: '--line',
	teksti: '--snow',
	teksti2: '--frost',
	himmea: '--mist',
	korostus: '--sun',
	korostusteksti: '--sun-ink',
	vaara: '--lingon'
};
/** Muut juurelle asetettavat muuttujat (poistetaan, kun ulkoasu vaihtuu). */
const MUUT = ['--sun-soft', '--scrim', '--maisema', '--taivas', '--radius'];

const OLETUSASETTELU: Asettelu = {
	navigaatio: 'yla',
	nosto: 'koko',
	kortit: 'pysty',
	otsikkofontti: 'oletus',
	pyoristys: null,
	kirjastoruudut: false
};

export const OLETUS_ID = 'deplex';

/** Sisäänrakennetut ulkoasut. Nimet ja kuvaukset käännöksistä (`settings.skins`). */
export const SISAANRAKENNETUT: UlkoasuManifest[] = [
	{ id: 'deplex', nimi: 'Deplex', pohja: 'tumma', varit: {}, asettelu: OLETUSASETTELU },
	{
		// Musta valkokangas: iso nostokuva, vaakakortit, punainen korostus vain toiminnoille.
		id: 'teatteri',
		nimi: 'Teatteri',
		pohja: 'tumma',
		varit: {
			tausta: '#141414',
			pinta: '#181818',
			pinta2: '#232323',
			pinta3: '#2f2f2f',
			viiva: '#333333',
			teksti: '#ffffff',
			teksti2: '#b3b3b3',
			himmea: '#808080',
			korostus: '#e50914',
			korostusteksti: '#ffffff',
			vaara: '#ff4d58'
		},
		asettelu: { navigaatio: 'yla', nosto: 'koko', kortit: 'vaaka', otsikkofontti: 'sans', pyoristys: 4, kirjastoruudut: false }
	},
	{
		// Kotipalvelin: sivupalkki, harmaa liukuväritausta, meripihkan korostus ja pystyjulisteet.
		id: 'meripihka',
		nimi: 'Meripihka',
		pohja: 'tumma',
		varit: {
			tausta: '#1f2326',
			pinta: '#282a2d',
			pinta2: '#32363a',
			pinta3: '#3c4045',
			viiva: '#43484d',
			teksti: '#eaeaea',
			teksti2: '#a8adb2',
			himmea: '#7b8086',
			korostus: '#e5a00d',
			korostusteksti: '#1f1300',
			vaara: '#ef6a6a'
		},
		asettelu: { navigaatio: 'sivu', nosto: 'kehys', kortit: 'pysty', otsikkofontti: 'sans', pyoristys: 4, kirjastoruudut: false }
	},
	{
		// Keskiyön sininen: tummansininen liukuväri, kirjastoruudut nostokuvan alla, pyöreät vaakakortit.
		id: 'keskiyo',
		nimi: 'Keskiyö',
		pohja: 'tumma',
		varit: {
			tausta: '#040714',
			pinta: '#0e1735',
			pinta2: '#1a2151',
			pinta3: '#2a3170',
			viiva: '#2a3170',
			teksti: '#f9f9f9',
			teksti2: '#cacbd0',
			himmea: '#a0a3a8',
			korostus: '#19a0ff',
			korostusteksti: '#040714',
			vaara: '#ff6b7a'
		},
		asettelu: { navigaatio: 'yla', nosto: 'kehys', kortit: 'vaaka', otsikkofontti: 'sans', pyoristys: 8, kirjastoruudut: true }
	},
	{
		// Turkoosi: musta yläpalkki, hiilenharmaa pohja, turkoosi kohdistus ja valkoiset päätoiminnot.
		id: 'turkoosi',
		nimi: 'Turkoosi',
		pohja: 'tumma',
		varit: {
			tausta: '#131415',
			pinta: '#1f2123',
			pinta2: '#292b2d',
			pinta3: '#33363a',
			viiva: '#3a3d40',
			teksti: '#f8f9fa',
			teksti2: '#b8babc',
			himmea: '#8a8c8e',
			korostus: '#29ccde',
			korostusteksti: '#00262b',
			vaara: '#f57f74'
		},
		asettelu: { navigaatio: 'yla', nosto: 'koko', kortit: 'vaaka', otsikkofontti: 'sans', pyoristys: 4, kirjastoruudut: false }
	}
];

/** Nykyinen ulkoasu komponenteille (Poster, etusivu). */
export const ulkoasu = $state<{ id: string; asettelu: Asettelu; pakotettu: string | null; omat: UlkoasuManifest[] }>({
	id: OLETUS_ID,
	asettelu: OLETUSASETTELU,
	pakotettu: null,
	omat: []
});

/** Kaikki valittavissa olevat ulkoasut (sisäänrakennetut ensin). */
export function kaikki(): UlkoasuManifest[] {
	return [...SISAANRAKENNETUT, ...ulkoasu.omat.map((m) => ({ ...m, oma: true }))];
}

export function hae(id: string): UlkoasuManifest | undefined {
	return kaikki().find((m) => m.id === id);
}

/** Paketin nimi kielellä `kieli` (tai englanniksi, suomeksi tai ensimmäinen). */
export function teksti(x: Teksti | null | undefined, kieli: string): string {
	if (!x) return '';
	if (typeof x === 'string') return x;
	return x[kieli] ?? x.en ?? x.fi ?? Object.values(x)[0] ?? '';
}

function rgb(hex: string): string {
	const n = parseInt(hex.slice(1), 16);
	return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
}

/**
 * Asettaa ulkoasun juurielementille. `id` = profiilin valinta; ylläpidon pakotus voittaa.
 * Kutsutaan teeman (`ilme.kayta`) jälkeen: Deplex-ulkoasussa teema päättää värit, muissa ulkoasu.
 */
export function kaytaUlkoasu(id: string | undefined, skins?: { forced: string | null; custom: UlkoasuManifest[] }): void {
	if (skins) {
		ulkoasu.omat = skins.custom ?? [];
		ulkoasu.pakotettu = skins.forced ?? null;
	}
	const valittu = hae(ulkoasu.pakotettu ?? id ?? OLETUS_ID) ?? SISAANRAKENNETUT[0];
	ulkoasu.id = valittu.id;
	ulkoasu.asettelu = { ...OLETUSASETTELU, ...valittu.asettelu };
	if (typeof document === 'undefined') return;
	const root = document.documentElement;
	const a = ulkoasu.asettelu;
	root.dataset.ulkoasu = valittu.id;
	root.dataset.nav = a.navigaatio;
	root.dataset.nosto = a.nosto;
	root.dataset.kortit = a.kortit;
	root.dataset.otsikkofontti = a.otsikkofontti;
	for (const v of [...Object.values(MUUTTUJAT), ...MUUT]) {
		// Deplex-ulkoasussa Oma-teeman korostuksen hoitaa ilme.kayta (kutsutaan juuri ennen tätä).
		if (valittu.id === OLETUS_ID && ['--sun', '--sun-ink', '--sun-soft'].includes(v)) continue;
		root.style.removeProperty(v);
	}
	if (valittu.id !== OLETUS_ID) {
		root.dataset.savy = valittu.pohja === 'vaalea' ? 'vaalea' : 'tumma';
		for (const [k, c] of Object.entries(valittu.varit) as [Vari, string][]) root.style.setProperty(MUUTTUJAT[k], c);
		if (valittu.varit.korostus) {
			root.style.setProperty('--sun-soft', `rgb(${rgb(valittu.varit.korostus)} / ${valittu.pohja === 'vaalea' ? 0.12 : 0.16})`);
		}
		if (valittu.varit.tausta) root.style.setProperty('--scrim', `rgb(${rgb(valittu.varit.tausta)} / 0.78)`);
		// Teemojen maisemakuvat eivät kuulu muihin ulkoasuihin.
		root.style.setProperty('--maisema', 'none');
		root.style.setProperty('--taivas', 'var(--night-0)');
		if (a.pyoristys !== null) root.style.setProperty('--radius', `${a.pyoristys}px`);
	}
	// Ulkoasupaketin oma CSS (sama alkuperä; CSP estää muut).
	const vanha = document.getElementById('ulkoasu-css') as HTMLLinkElement | null;
	const href = valittu.css && ulkoasu.omat.some((m) => m.id === valittu.id) ? `/ulkoasut/${valittu.id}/${valittu.css}` : null;
	if (!href) vanha?.remove();
	else if (!vanha || vanha.getAttribute('href') !== href) {
		const l = vanha ?? document.createElement('link');
		l.id = 'ulkoasu-css';
		l.rel = 'stylesheet';
		l.href = href;
		if (!vanha) document.head.appendChild(l);
	}
	const meta = document.querySelector('meta[name="theme-color"]');
	const bg = getComputedStyle(root).getPropertyValue('--night-0').trim();
	if (meta && bg) meta.setAttribute('content', bg);
}
