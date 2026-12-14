// Deplex 0.28.0 (Median 1.15.0:sta): matkalataukset offline-katseluun selaimessa ja Koti-valikon sovelluksessa
// (iPhone, iPad, tietokoneen selain: lento, mökki). Puhelinsovelluksilla (Android, Sailfish) on omat lataukset.
// 0.29.0: työpöytäsovelluksessa ("natiivi") palvelin valmistelee version kuten selaimessa, mutta tiedostot lataa
// sovellus omaan kansioonsa allekirjoitetuilla osoitteilla (/api/matka/{avain}/linkit), ja mpv toistaa ne.
//
// Kulku: "Lataa matkalle" → palvelin tekee matkaversion (1.14, /api/items/{id}/matka) → video, tekstitykset ja juliste
// ladataan puhelimen muistiin (OPFS, /lataaja.js) → katselu ilman verkkoa (/paikallinen/…, service worker).
// Tiedot pidetään selaimen muistissa (localStorage). Koti-valikon sovelluksella on oma muistinsa: sinne ladattu
// näkyy vain siellä. iOS ei myönnä pysyvää tilaa (todettu 8.12.), joten tiedostojen eheys tarkistetaan aina
// sovellusta avattaessa ("valmis matkalle"). Katselukohta palautetaan palvelimelle, kun verkko palaa.
import { ApiError, api, get, post } from './api';
import { session } from './session.svelte';
import { android as androidSovellus } from './android';
import { komento, mpvTila, sovelluksenLataukset, tyopoyta } from './tyopoyta';

export type LatausTila = 'palvelin' | 'jonossa' | 'ladataan' | 'pysaytetty' | 'valmis' | 'virhe' | 'puuttuu';

export interface MatkaTeksti {
	n: number;
	kieli: string | null;
	nimi: string;
	tiedosto: string;
}

export interface Lataus {
	avain: string;
	itemId: string;
	lahdeId: string;
	nimi: string;
	tyyppi: string;
	sarja: string | null;
	kesto: number | null;
	/** Julisteen tiedosto muistissa (null = ei julistetta). */
	juliste: string | null;
	julisteUrl: string | null;
	koko: number;
	ladattu: number;
	tila: LatausTila;
	/** Palvelimen edistys (0–1), kun tila = palvelin. */
	edistys: number;
	virhe: string | null;
	tekstit: MatkaTeksti[];
	lisatty: number;
	/** Katselukohta sekunteina ja onko se vielä palauttamatta palvelimelle. */
	kohta: number;
	katsottu: boolean;
	synkronoitava: boolean;
	/** Käyttäjä pysäytti: jono ei jatka ennen kuin painetaan Jatka. */
	tauko?: boolean;
}

interface PalvelimenTila {
	avain: string;
	itemId?: string;
	lahdeId?: string;
	tila: 'ei' | 'jonossa' | 'tekeilla' | 'valmis' | 'virhe';
	nimi?: string;
	edistys?: number;
	koko?: number | null;
	kesto?: number | null;
	syy?: string | null;
	video?: string | null;
	tekstit?: { n: number; kieli: string | null; nimi: string; osoite: string }[];
}

export interface Kohde {
	id: string;
	name: string;
	type: string;
	seriesName?: string | null;
	runtimeTicks?: number | null;
	images?: { poster?: string | null; still?: string | null } | null;
}

const AVAIN = 'deplex-lataukset-v1';
const KAYTOSSA = 'deplex-matka-kaytossa';
const TICKS = 10_000_000;
const KESKEN: LatausTila[] = ['palvelin', 'jonossa', 'pysaytetty'];

const odota = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** 1.15.1: iPhone ja iPad keskeyttävät taustalla olevan sovelluksen lataukset; muualla (Mac, Windows, Android)
 *  jono jatkuu myös, kun ikkuna on pienennetty tai toisen takana. iPadOS esittäytyy Macina, joten kosketus ratkaisee. */
export function taustaKatkaisee(): boolean {
	if (typeof navigator === 'undefined') return false;
	const ua = navigator.userAgent;
	return /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
}
/** Työpöytäsovelluksen lataus (desktop/src/lataukset.rs). */
interface SovelluksenLataus {
	avain: string;
	itemId: string;
	lahdeId: string;
	nimi: string;
	tyyppi: string;
	sarja: string | null;
	kesto: number | null;
	koko: number;
	ladattu: number;
	tila: string;
	virhe: string | null;
	tekstit: MatkaTeksti[];
	juliste: string | null;
	lisatty: number;
	kohta: number;
	katsottu: boolean;
	synkronoitava: boolean;
	palvelin: string;
	tauko: boolean;
}

const SOVELLUKSEN_TILAT: LatausTila[] = ['jonossa', 'ladataan', 'pysaytetty', 'valmis', 'virhe', 'puuttuu'];

function sovelluksesta(x: SovelluksenLataus): Lataus {
	return {
		avain: x.avain,
		itemId: x.itemId,
		lahdeId: x.lahdeId,
		nimi: x.nimi,
		tyyppi: x.tyyppi,
		sarja: x.sarja,
		kesto: x.kesto,
		juliste: null,
		julisteUrl: null,
		koko: x.koko,
		ladattu: x.ladattu,
		tila: SOVELLUKSEN_TILAT.includes(x.tila as LatausTila) ? (x.tila as LatausTila) : 'virhe',
		edistys: 0,
		virhe: x.virhe,
		tekstit: x.tekstit,
		lisatty: x.lisatty,
		kohta: x.kohta,
		katsottu: x.katsottu,
		synkronoitava: x.synkronoitava,
		tauko: x.tauko
	};
}

const naky = () => !taustaKatkaisee() || document.visibilityState === 'visible';
export const videoTiedosto = (l: Lataus) => `dl-${l.avain}.mp4`;
export const paikallinen = (tiedosto: string) => `/paikallinen/${tiedosto}`;

function lue(): Lataus[] {
	try {
		const v = JSON.parse(localStorage.getItem(AVAIN) || '[]');
		return Array.isArray(v) ? v : [];
	} catch {
		return [];
	}
}

class Matka {
	/** Palvelin tarjoaa matkaversiot (1.14; muistetaan, jotta offline-tila tietää). */
	kaytossa = $state(false);
	lataukset = $state<Lataus[]>([]);
	nopeus = $state(0);
	/** Eheys tarkistettu tällä avauksella (valmis matkalle -merkintä). */
	tarkistettu = $state(false);
	tila = $state<{ kaytetty: number; kiintio: number } | null>(null);
	pysyva = $state<boolean | null>(null);
	verkossa = $state(typeof navigator === 'undefined' ? true : navigator.onLine);
	private kaynnistetty = false;
	private ajossa = false;
	private saie: Worker | null = null;
	private odottaja: ((m: { tyyppi: string; viesti?: string; pos?: number }) => void) | null = null;
	private tallennusAjastin: ReturnType<typeof setTimeout> | null = null;
	/** 0.29.0: työpöytäsovellus tekee lataukset itse. */
	natiivi = false;
	/** Sovelluksen lataukset (viimeisin luku) ja palvelimella valmisteltavat (vain tällä sivulla). */
	private sovelluksen: SovelluksenLataus[] = [];
	private valmisteltavat = new Set<string>();

	/** Sovelluksen käynnistyksessä: tiedot muistista, eheys, keskeneräiset jatkuvat ja katselukohdat palvelimelle. */
	init(): void {
		if (this.kaynnistetty || typeof window === 'undefined') return;
		this.kaynnistetty = true;
		this.natiivi = sovelluksenLataukset();
		// Työpöydällä sovellus pitää kirjaa latauksista; sivulle jäävät vain palvelimella valmisteltavat.
		this.lataukset = this.natiivi ? lue().filter((l) => l.tila === 'palvelin') : lue();
		if (this.natiivi) {
			for (const l of this.lataukset) this.valmisteltavat.add(l.avain);
			setInterval(() => void this.paivitaSovelluksesta(), 1500);
		}
		try {
			this.kaytossa = localStorage.getItem(KAYTOSSA) === '1';
		} catch {
			/* yksityinen selaus */
		}
		window.addEventListener('online', () => {
			this.verkossa = true;
			void this.synkronoi();
			void this.aja();
		});
		window.addEventListener('offline', () => (this.verkossa = false));
		document.addEventListener('visibilitychange', () => {
			if (document.visibilityState === 'visible') void this.aja();
		});
		void this.tarkista().then(() => this.aja());
		void this.paivitaTila();
	}

	/** Palvelimen asetus (config.matka) ja istunto: service worker vain selaimeen (ei televisio eikä kioski). */
	asetus(kaytossa: boolean): void {
		this.kaytossa = kaytossa;
		try {
			localStorage.setItem(KAYTOSSA, kaytossa ? '1' : '0');
		} catch {
			/* ei muistia */
		}
		if (kaytossa && session.me?.kind === 'selain' && !tyopoyta() && !androidSovellus() && 'serviceWorker' in navigator) {
			// Työpöytäsovellus ja puhelinsovellus eivät tarvitse service workeria (omat lataukset, oma offline-sivu).
			navigator.serviceWorker.register('/service-worker.js', { scope: '/', updateViaCache: 'none' }).catch(() => {});
		}
		void this.synkronoi();
		void this.aja();
	}

	/** Saako tämä profiili ladata (aikuisprofiili selaimessa, kuten "Lataa tiedostona"; palvelin päättää).
	 *  Puhelin- ja työpöytäsovelluksessa lataukset tehdään sovelluksen omilla keinoilla. */
	get sallittu(): boolean {
		const me = session.me;
		return this.kaytossa && !!me?.profile && me.profile.kind !== 'child' && me.kind === 'selain' && (!tyopoyta() || this.natiivi) && !androidSovellus();
	}

	get valmiit(): Lataus[] {
		return this.lataukset.filter((l) => l.tila === 'valmis');
	}

	kohteelle(itemId: string): Lataus | undefined {
		const id = itemId.replace(/-/g, '').toLowerCase();
		return this.lataukset.find((l) => l.itemId === id);
	}

	private tallenna(heti = false): void {
		const kirjoita = () => {
			this.tallennusAjastin = null;
			try {
				localStorage.setItem(AVAIN, JSON.stringify(this.lataukset));
			} catch {
				/* muisti täynnä: tiedot säilyvät tämän avauksen ajan */
			}
		};
		if (heti) {
			if (this.tallennusAjastin) clearTimeout(this.tallennusAjastin);
			kirjoita();
		} else if (!this.tallennusAjastin) {
			this.tallennusAjastin = setTimeout(kirjoita, 1000);
		}
	}

	private muuta(avain: string, muutos: Partial<Lataus>, heti = true): void {
		this.lataukset = this.lataukset.map((l) => (l.avain === avain ? { ...l, ...muutos } : l));
		this.tallenna(heti);
	}

	/** 0.29.0: sovelluksen lataukset ja palvelimella valmisteltavat samaan listaan. */
	async paivitaSovelluksesta(): Promise<void> {
		if (!this.natiivi) return;
		let lista: { lataukset: SovelluksenLataus[]; nopeus: number; kaytetty: number };
		try {
			lista = await komento('lataukset_lista');
		} catch {
			return;
		}
		// 0.34.3: kysely toistuu 1,5 s välein; muuttumaton lista ei piirrä sivua uudelleen.
		const tunniste = JSON.stringify(lista) + '|' + [...this.valmisteltavat].join(',');
		if (tunniste === this.edellinenLista) return;
		this.edellinenLista = tunniste;
		this.sovelluksen = lista.lataukset;
		this.nopeus = lista.nopeus;
		const valmisteilla = this.lataukset.filter((l) => this.valmisteltavat.has(l.avain));
		const omat = lista.lataukset.filter((x) => !this.valmisteltavat.has(x.avain)).map(sovelluksesta);
		// Juliste: sovelluksen kansiota sivu ei lue, joten palvelimen kuva, kun verkko on.
		for (const l of omat) l.julisteUrl = this.julisteet.get(l.itemId) ?? `/img/${l.itemId}/poster`;
		this.lataukset = [...omat, ...valmisteilla];
	}

	private julisteet = new Map<string, string>();
	private edellinenLista = '';

	async paivitaTila(): Promise<void> {
		if (this.natiivi) {
			this.tila = null;
			return;
		}
		try {
			const a = await navigator.storage.estimate();
			this.tila = { kaytetty: a.usage ?? 0, kiintio: a.quota ?? 0 };
			this.pysyva = await navigator.storage.persisted();
		} catch {
			/* ei tukea */
		}
	}

	/** Lisää kohteen ladattavaksi. Kutsutaan painalluksesta (pysyvää tilaa pyydetään samalla). */
	async lisaa(k: Kohde): Promise<void> {
		try {
			this.pysyva = (await navigator.storage.persisted()) || (await navigator.storage.persist());
		} catch {
			/* ei tukea */
		}
		const v = await post<PalvelimenTila>(`/api/items/${k.id}/matka`, {});
		if (this.natiivi) {
			const juliste = k.images?.poster ?? k.images?.still;
			if (juliste) this.julisteet.set(k.id.replace(/-/g, '').toLowerCase(), juliste);
			const s = this.sovelluksen.find((x) => x.avain === v.avain);
			if (s && (s.tila === 'valmis' || s.tila === 'ladataan' || s.tila === 'jonossa')) return;
			this.valmisteltavat.add(v.avain);
		}
		const vanha = this.lataukset.find((l) => l.avain === v.avain);
		if (vanha && vanha.tila !== 'virhe' && vanha.tila !== 'puuttuu') return;
		const uusi: Lataus = {
			avain: v.avain,
			itemId: (v.itemId ?? k.id).replace(/-/g, '').toLowerCase(),
			lahdeId: v.lahdeId ?? k.id,
			nimi: v.nimi ?? k.name,
			tyyppi: k.type,
			sarja: k.seriesName ?? null,
			kesto: v.kesto ?? (k.runtimeTicks ? Math.round(k.runtimeTicks / TICKS) : null),
			juliste: null,
			julisteUrl: k.images?.poster ?? k.images?.still ?? null,
			koko: 0,
			ladattu: vanha?.ladattu ?? 0,
			tila: 'palvelin',
			edistys: v.edistys ?? 0,
			virhe: null,
			tekstit: [],
			lisatty: Date.now(),
			kohta: vanha?.kohta ?? 0,
			katsottu: false,
			synkronoitava: false
		};
		this.lataukset = [...this.lataukset.filter((l) => l.avain !== v.avain), uusi];
		this.tallenna(true);
		void this.aja();
	}

	/** Pysäytetty, epäonnistunut tai muistista kadonnut lataus uudelleen jonoon. */
	jatka(avain: string): void {
		const l = this.lataukset.find((x) => x.avain === avain);
		if (!l) return;
		if (this.natiivi) {
			// Uudet osoitteet palvelimelta; sovellus jatkaa keskeneräistä tiedostoa siitä mihin jäi.
			this.valmisteltavat.add(avain);
			this.lataukset = this.lataukset.map((x) => (x.avain === avain ? { ...x, tila: 'palvelin', virhe: null, tauko: false } : x));
			this.tallenna(true);
			void this.aja();
			return;
		}
		this.muuta(avain, { tila: l.koko && l.ladattu < l.koko ? 'pysaytetty' : 'palvelin', virhe: null, tauko: false });
		void this.aja();
	}

	pysayta(avain: string): void {
		const l = this.lataukset.find((x) => x.avain === avain);
		if (!l) return;
		if (this.natiivi && !this.valmisteltavat.has(avain)) {
			void komento('lataus_pysayta', { avain }).then(() => this.paivitaSovelluksesta());
			return;
		}
		this.muuta(avain, { tauko: true, tila: l.tila === 'palvelin' || l.tila === 'jonossa' ? 'pysaytetty' : l.tila });
		if (l.tila === 'ladataan') this.saie?.postMessage({ tyyppi: 'pysayta' });
	}

	async poista(avain: string): Promise<void> {
		if (this.natiivi) {
			this.valmisteltavat.delete(avain);
			this.lataukset = this.lataukset.filter((x) => x.avain !== avain);
			this.tallenna(true);
			await komento('lataus_poista', { avain }).catch(() => {});
			await this.paivitaSovelluksesta();
			return;
		}
		const l = this.lataukset.find((x) => x.avain === avain);
		if (l?.tila === 'ladataan') {
			this.saie?.postMessage({ tyyppi: 'pysayta' });
			await odota(500);
		}
		this.lataukset = this.lataukset.filter((x) => x.avain !== avain);
		this.tallenna(true);
		await this.siivoa();
		await this.paivitaTila();
	}

	/** Muistin tiedostot, joita ei ole listalla (esim. keskeytynyt poisto), pois. Vain dl-alkuiset. */
	async siivoa(): Promise<void> {
		if (this.natiivi) return;
		try {
			const juuri = await navigator.storage.getDirectory();
			const tunnetut = new Set(this.lataukset.map((l) => l.avain));
			// eslint-disable-next-line @typescript-eslint/no-explicit-any
			for await (const nimi of (juuri as any).keys() as AsyncIterable<string>) {
				const m = /^dl-([0-9a-f]{24})[.]/.exec(nimi);
				if (m && !tunnetut.has(m[1])) await juuri.removeEntry(nimi).catch(() => {});
			}
		} catch {
			/* ei tukea */
		}
	}

	/** Eheys: valmiin videon koko ja tekstitykset muistissa. Puuttuva merkitään ("lataa uudelleen"). */
	async tarkista(): Promise<void> {
		if (this.natiivi) {
			await this.paivitaSovelluksesta();
			this.tarkistettu = true;
			return;
		}
		try {
			const juuri = await navigator.storage.getDirectory();
			const koko = async (nimi: string) => {
				try {
					return (await (await juuri.getFileHandle(nimi)).getFile()).size;
				} catch {
					return -1;
				}
			};
			for (const l of this.lataukset) {
				if (l.tila === 'ladataan') this.muuta(l.avain, { tila: 'pysaytetty' }, false);
				if (l.tila !== 'valmis') continue;
				const v = await koko(videoTiedosto(l));
				let ok = v === l.koko && v > 0;
				for (const t of l.tekstit) if (ok && (await koko(t.tiedosto)) < 0) ok = false;
				if (!ok) this.muuta(l.avain, { tila: 'puuttuu', ladattu: Math.max(0, v) }, false);
			}
			this.tallenna(true);
			await this.siivoa();
		} catch {
			/* ei tukea: listaa ei voi tarkistaa */
		}
		this.tarkistettu = true;
	}

	/** Jono: yksi kerrallaan, vain verkossa ja sovellus etualalla (iOS katkaisee taustalla). */
	async aja(): Promise<void> {
		if (this.ajossa || !navigator.onLine || !this.sallittu) return;
		this.ajossa = true;
		try {
			for (;;) {
				if (!navigator.onLine || !naky()) break;
				const l = this.lataukset.find((x) => (this.natiivi ? this.valmisteltavat.has(x.avain) && x.tila === 'palvelin' : KESKEN.includes(x.tila)) && !x.tauko);
				if (!l) break;
				await this.kasittele(l.avain);
			}
		} finally {
			this.ajossa = false;
			void this.paivitaTila();
		}
	}

	private async kasittele(avain: string): Promise<void> {
		const l0 = this.lataukset.find((x) => x.avain === avain);
		if (!l0) return;
		let v: PalvelimenTila;
		try {
			v = await post<PalvelimenTila>(`/api/items/${l0.itemId}/matka`, {});
			while (v.tila === 'jonossa' || v.tila === 'tekeilla') {
				this.muuta(avain, { tila: 'palvelin', edistys: v.edistys ?? 0 }, false);
				await odota(4000);
				const nyt = this.lataukset.find((x) => x.avain === avain);
				if (!nyt || nyt.tila !== 'palvelin' || nyt.tauko) return;
				v = await get<PalvelimenTila>(`/api/items/${l0.itemId}/matka`);
			}
		} catch (e) {
			const viesti = e instanceof ApiError ? `${e.status} ${e.code}` : String(e);
			this.muuta(avain, { tila: navigator.onLine ? 'virhe' : 'pysaytetty', virhe: navigator.onLine ? viesti : null });
			return;
		}
		if (v.avain !== avain) {
			// Palvelin valitsi toisen version (esim. profiilin äänikieli muuttui): pidetään tämä, haetaan uusi.
			this.muuta(avain, { tila: 'virhe', virhe: 'versio vaihtui: lataa uudelleen' });
			return;
		}
		if (v.tila !== 'valmis' || !v.video) {
			this.muuta(avain, { tila: 'virhe', virhe: v.syy ?? v.tila });
			return;
		}
		if (this.natiivi) {
			await this.sovellukselle(avain, v);
			return;
		}
		let koko = 0;
		try {
			const h = await fetch(v.video, { method: 'HEAD', credentials: 'same-origin' });
			koko = Number(h.headers.get('content-length')) || 0;
		} catch {
			/* koko selviää latauksesta */
		}
		const tekstit: MatkaTeksti[] = (v.tekstit ?? []).map((t) => ({ n: t.n, kieli: t.kieli, nimi: t.nimi, tiedosto: `dl-${avain}.${t.n}.vtt` }));
		const l = this.lataukset.find((x) => x.avain === avain) ?? l0;
		const juliste = l.julisteUrl ? `dl-${avain}.jpg` : null;
		const liitteet = [
			...(v.tekstit ?? []).map((t) => ({ url: t.osoite, nimi: `dl-${avain}.${t.n}.vtt` })),
			...(juliste && l.julisteUrl ? [{ url: l.julisteUrl + (l.julisteUrl.includes('?') ? '&' : '?') + 'w=400', nimi: juliste, valinnainen: true }] : [])
		];
		this.muuta(avain, { tila: 'ladataan', koko, kesto: v.kesto ?? l.kesto, nimi: v.nimi ?? l.nimi, tekstit, juliste, virhe: null });
		const tulos = await this.lataa({ avain, url: v.video, nimi: `dl-${avain}.mp4`, koko, liitteet });
		if (tulos.tyyppi === 'valmis') {
			this.muuta(avain, { tila: 'valmis', ladattu: tulos.pos ?? koko, koko: koko || tulos.pos || 0 });
		} else if (tulos.tyyppi === 'pysaytetty' || !navigator.onLine || !naky()) {
			this.muuta(avain, { tila: 'pysaytetty' });
		} else {
			this.muuta(avain, { tila: 'virhe', virhe: tulos.viesti ?? null });
		}
	}

	/** 0.29.0: valmis versio sovellukselle ladattavaksi (allekirjoitetut osoitteet, 24 h). */
	private async sovellukselle(avain: string, v: PalvelimenTila): Promise<void> {
		const l = this.lataukset.find((x) => x.avain === avain);
		if (!l) return;
		try {
			const linkit = await get<{ video: string; tekstit: { n: number; kieli: string | null; nimi: string; osoite: string }[] }>(`/api/matka/${avain}/linkit`);
			const juliste = l.julisteUrl ? l.julisteUrl + (l.julisteUrl.includes('?') ? '&' : '?') + 'w=400' : null;
			await komento('lataus_lisaa', {
				lataus: {
					avain,
					itemId: l.itemId,
					lahdeId: l.lahdeId,
					nimi: v.nimi ?? l.nimi,
					tyyppi: l.tyyppi,
					sarja: l.sarja,
					kesto: v.kesto ?? l.kesto,
					video: linkit.video,
					tekstit: linkit.tekstit,
					juliste
				}
			});
			if (l.julisteUrl) this.julisteet.set(l.itemId, l.julisteUrl);
			this.valmisteltavat.delete(avain);
			this.lataukset = this.lataukset.filter((x) => x.avain !== avain);
			this.tallenna(true);
			await this.paivitaSovelluksesta();
		} catch (e) {
			const viesti = e instanceof ApiError ? `${e.status} ${e.code}` : String(e);
			this.muuta(avain, { tila: 'virhe', virhe: viesti });
		}
	}

	private lataa(viesti: { avain: string; url: string; nimi: string; koko: number; liitteet: { url: string; nimi: string; valinnainen?: boolean }[] }) {
		return new Promise<{ tyyppi: string; viesti?: string; pos?: number }>((valmis) => {
			if (!this.saie) {
				this.saie = new Worker('/lataaja.js');
				this.saie.onmessage = (e) => {
					const m = e.data;
					if (m.tyyppi === 'edistys') {
						this.nopeus = m.nopeus;
						this.muuta(m.avain, { ladattu: m.pos }, false);
					} else if (this.odottaja) {
						const o = this.odottaja;
						this.odottaja = null;
						o(m);
					}
				};
			}
			this.odottaja = valmis;
			this.saie.postMessage({ tyyppi: 'lataa', ...viesti });
		});
	}

	/** Katselukohta talteen (soitin kutsuu muutaman sekunnin välein ja pysäytettäessä). */
	kohta(avain: string, sekunnit: number, loppu: boolean): void {
		if (this.natiivi) {
			void komento('lataus_kohta', { avain, sekunnit, loppu });
			return;
		}
		this.muuta(avain, { kohta: loppu ? 0 : Math.floor(sekunnit), katsottu: loppu, synkronoitava: true }, true);
	}

	/** Katselukohdat palvelimelle (Jellyfin: pysäytys annetussa kohdassa). Kun verkko ja istunto ovat kunnossa. */
	async synkronoi(): Promise<void> {
		if (!navigator.onLine || !session.me?.profile) return;
		if (this.natiivi) {
			await this.paivitaSovelluksesta();
			for (const x of this.sovelluksen.filter((s) => s.synkronoitava && s.palvelin === location.origin)) {
				const kohta = x.katsottu && x.kesto ? x.kesto : x.kohta;
				try {
					await api('POST', '/api/playback/report', {
						event: 'stop',
						itemId: x.itemId,
						mediaSourceId: x.lahdeId,
						positionTicks: Math.round(kohta * TICKS),
						isPaused: true,
						playMethod: 'DirectPlay'
					});
					await komento('lataus_synkronoitu', { avain: x.avain });
				} catch {
					return;
				}
			}
			return;
		}
		for (const l of this.lataukset.filter((x) => x.synkronoitava)) {
			const kesto = l.kesto ?? 0;
			const kohta = l.katsottu && kesto ? kesto : l.kohta;
			try {
				await api('POST', '/api/playback/report', {
					event: 'stop',
					itemId: l.itemId,
					mediaSourceId: l.lahdeId,
					positionTicks: Math.round(kohta * TICKS),
					isPaused: true,
					playMethod: 'DirectPlay'
				});
				this.muuta(l.avain, { synkronoitava: false });
			} catch {
				return;
			}
		}
	}
}

export const matka = new Matka();

/** 0.29.0: työpöytäsovelluksen toisto: mpv toistaa tiedoston sovelluksen kansiosta. Kohta talteen 3 s välein. */
export async function toistaSovelluksessa(avain: string, valmis: () => void): Promise<() => void> {
	await komento('lataus_toista', { avain });
	const ajastin = setInterval(async () => {
		const tila = await mpvTila();
		if (!tila) return;
		if (tila.aika > 0) {
			const loppu = !tila.kaynnissa && tila.kesto > 0 && tila.aika >= tila.kesto - 30;
			matka.kohta(avain, tila.aika, loppu);
		}
		if (!tila.kaynnissa) {
			clearInterval(ajastin);
			void matka.synkronoi();
			valmis();
		}
	}, 3000);
	return () => clearInterval(ajastin);
}
