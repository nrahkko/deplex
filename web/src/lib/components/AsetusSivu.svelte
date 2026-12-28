<script lang="ts">
	import { goto } from '$app/navigation';
	import { android as androidSovellus, androidille } from '$lib/android';
	import { page } from '$app/state';
	import { tick } from 'svelte';
	import { ApiError, del, get, patch, post, putBlob } from '$lib/api';
	import { catalog } from '$lib/catalog.svelte';
	import { dateLocale, t, timeOfDay } from '$lib/i18n';
	import { login, session } from '$lib/session.svelte';
	import type { Appearance, Device, Me, Profile, Theme } from '$lib/types';
	import { KOROSTUKSET, luettavaKorostus, OLETUS } from '$lib/ilme';
	import Avatar from '$lib/components/Avatar.svelte';
	import AvatarUpload from '$lib/components/AvatarUpload.svelte';
	import BugReportsAdmin from '$lib/components/BugReportsAdmin.svelte';
	import WishesAdmin from '$lib/components/WishesAdmin.svelte';
	import RadioSourcesAdmin from '$lib/components/RadioSourcesAdmin.svelte';
	import SongWishesAdmin from '$lib/components/SongWishesAdmin.svelte';
	import StatsAdmin from '$lib/components/StatsAdmin.svelte';
	import LiveAdmin from '$lib/components/LiveAdmin.svelte';
	import TvAdmin from '$lib/components/TvAdmin.svelte';
	import KanavalahteetAdmin from '$lib/components/KanavalahteetAdmin.svelte';
	import NewPinDialog from '$lib/components/NewPinDialog.svelte';
	import PinDialog from '$lib/components/PinDialog.svelte';
	import AvainAsetukset from '$lib/components/AvainAsetukset.svelte';
	import KieliValinta from '$lib/components/KieliValinta.svelte';
	import SoitinAsetukset from '$lib/components/SoitinAsetukset.svelte';
	import SovellusLataus from '$lib/components/SovellusLataus.svelte';
	import UutuusAsetukset from '$lib/components/UutuusAsetukset.svelte';
	import YksityisyysAsetukset from '$lib/components/YksityisyysAsetukset.svelte';
	import SuoraTvAdmin from '$lib/components/SuoraTvAdmin.svelte';
	import MatkaAdmin from '$lib/components/MatkaAdmin.svelte';
	import LiitannaisetAdmin from '$lib/components/LiitannaisetAdmin.svelte';
	import JarjestelmaAdmin from '$lib/components/JarjestelmaAdmin.svelte';
	import PaivityksetAdmin from '$lib/components/PaivityksetAdmin.svelte';
	import TiliAsetukset from '$lib/components/TiliAsetukset.svelte';
	import KutsutAdmin from '$lib/components/KutsutAdmin.svelte';
	import VarmuuskopioAdmin from '$lib/components/VarmuuskopioAdmin.svelte';
	import LokiAdmin from '$lib/components/LokiAdmin.svelte';
	import LinkkikortitAdmin from '$lib/components/LinkkikortitAdmin.svelte';
	import UlkoasutAdmin from '$lib/components/UlkoasutAdmin.svelte';
	import TekoalyAdmin from '$lib/components/TekoalyAdmin.svelte';
	import KielimalliAdmin from '$lib/components/KielimalliAdmin.svelte';
	import AvustajaAdmin from '$lib/components/AvustajaAdmin.svelte';
	import KirjastotAdmin from '$lib/components/KirjastotAdmin.svelte';
	import { ts } from '$lib/i18n/setup';
	import { kaikki as kaikkiUlkoasut, ulkoasu, teksti as ulkoasuTeksti, type UlkoasuManifest } from '$lib/ulkoasu.svelte';
	import JellyfinTehtavat from '$lib/components/JellyfinTehtavat.svelte';
	import { livetv } from '$lib/livetv.svelte';
	import ProfileEditor, { type ProfileInput } from '$lib/components/ProfileEditor.svelte';
	import AlkuteemaAdmin from '$lib/components/AlkuteemaAdmin.svelte';
	import LiitetytLaitteet from '$lib/components/LiitetytLaitteet.svelte';
	import KuvatAsetukset from '$lib/components/KuvatAsetukset.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { lista as listaaAvaimet } from '$lib/avain';
	import { soitin } from '$lib/soitin.svelte';
	import { getQuality, type Quality } from '$lib/quality';
	import { KIELET, locale } from '$lib/i18n';
	import type { AdminWishList, BugReportList, LiveNyt } from '$lib/types';

	interface AdminStatus {
		engine: { ready: boolean; version: string | null; error: string | null };
		libraries: { id: string; name: string; type: string; paths: number | null; refreshStatus: string | null; refreshProgress: number | null; unreadable?: number | null }[];
		counts: { movies: number; series: number; episodes: number; albums?: number | null; songs?: number | null } | null;
		scan: { state: string; progress: number | null; lastResult: { status: string; endTime: string } | null } | null;
		hwaccel: string | null;
	}

	const THEMES: Theme[] = ['yo', 'kaamos', 'ruska', 'valo', 'oma'];
	/** beta.47: kuvateemat — Deplexin demojulisteiden paletit ja tunturimaisema (app.css, tools/teemat/maisemat.py). */
	const KUVATEEMAT: Theme[] = ['pitkayo', 'porotie', 'lasisatama', 'juhannus', 'kupari', 'revontulet', 'yojuna', 'tundra'];
	const POHJAT: Appearance['base'][] = ['dark', 'light', 'system'];
	const KOOT: Appearance['textSize'][] = ['normal', 'large', 'larger'];
	const TIHEYDET: Appearance['density'][] = ['comfortable', 'compact'];

	const me = $derived(session.me);
	const profile = $derived(me?.profile ?? null);
	const isOwner = $derived(profile?.kind === 'owner');

	let profiles = $state<Profile[]>([]);
	let editing = $state<{ profile: Profile | null } | null>(null);
	let pinFor = $state<Profile | null>(null);
	let ownerPin = $state(false);
	let pinPrompt = $state<((ok: boolean) => void) | null>(null);
	let status = $state<AdminStatus | null>(null);
	// beta.28: ylläpitorajapinnat (/api/admin/*) toimivat vain kotiverkossa ja meshissä (Traefikin
	// media-sisainen). Kodin ulkopuolelta Traefik vastaa 403 ilman JSONia. 1.11.2026 kuusi samanaikaista
	// 403:a eri ylläpitopolkuihin sai CrowdSecin estämään ylläpitäjän puhelimen osoitteen 4 tunniksi
	// (http-admin-interface-probing: 3 eri polkua 403/404). Siksi ensin yksi koetus (/api/admin/status),
	// ja muut ylläpitonäkymät ladataan vasta kun se onnistuu.
	let adminReach = $state<'tuntematon' | 'ok' | 'sisaverkko'>('tuntematon');

	// beta.60: puhelinsovelluksen ensiasennus (Tämä laite). Latauspainike vain Android-selaimessa; muualla ohje.
	type Sovellus = { versionName: string; koko: number; osoite: string };
	let sovellus = $state<Sovellus | null>(null);
	const android = typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent);
	// 0.4: Deplex sovellukseksi tietokoneelle (Mac, Windows ja Linux): selaimen oma asennus manifestin pohjalta, ei erillistä
	// työpöytäsovellusta. Chrome ja Edge antavat asennuskehotteen (beforeinstallprompt), Safarissa Arkisto → Lisää Dockiin.
	const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
	const tietokone =
		!!ua && !/Android|iPhone|iPad|iPod|Mobile|SMART-TV|Tizen|Web0S|CrKey/i.test(ua) && !(/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
	const safari = /Safari\//.test(ua) && !/Chrome|Chromium|Edg\//.test(ua);
	const chromium = /Chrome\/|Chromium\/|Edg\//.test(ua) && !/OPR\//.test(ua);
	type Kehote = Event & { prompt: () => Promise<void>; userChoice: Promise<{ outcome: string }> };
	let kehote = $state<Kehote | null>(null);
	let asennettu = $state(
		typeof window !== 'undefined' &&
			(window.matchMedia?.('(display-mode: standalone)').matches || (navigator as Navigator & { standalone?: boolean }).standalone === true)
	);
	$effect(() => {
		const tallenna = (e: Event) => {
			e.preventDefault();
			kehote = e as Kehote;
		};
		const valmis = () => {
			asennettu = true;
			kehote = null;
		};
		window.addEventListener('beforeinstallprompt', tallenna);
		window.addEventListener('appinstalled', valmis);
		return () => {
			window.removeEventListener('beforeinstallprompt', tallenna);
			window.removeEventListener('appinstalled', valmis);
		};
	});
	async function asennaSovellukseksi() {
		const e = kehote;
		if (!e) return;
		await e.prompt();
		const { outcome } = await e.userChoice;
		kehote = null;
		if (outcome === 'accepted') asennettu = true;
	}
	$effect(() => {
		if (alue !== 'asetukset' || osio !== 'laite' || me?.kind === 'laite') return;
		get<{ sovellus: Sovellus | null }>('/api/me/mobiilisovellus').then((r) => (sovellus = r.sovellus)).catch(() => (sovellus = null));
	});
	const megatavut = (n: number): string => `${(n / 1048576).toLocaleString(dateLocale, { maximumFractionDigits: 1 })} MB`;

	// beta.59 (päätös 10.11.2026, vaihtoehto C, claude/…asetukset-selkeyttamisehdotus): asetukset viiteen osioon
	// (/asetukset) ja palvelimen ylläpito omaksi näkymäkseen (/yllapito). Ilman ?osio= näytetään yleiskuva:
	// osiot nykyisine arvoineen ja haku. Tietokoneella osiot myös vasemmassa sivupalkissa.
	let { alue = 'asetukset' }: { alue?: Alue } = $props();

	type Alue = 'asetukset' | 'yllapito';
	type AOsio = 'profiili' | 'toisto' | 'ilmoitukset' | 'yksityisyys' | 'laite' | 'turvallisuus' | 'perhe';
	type YOsio = 'live' | 'tila' | 'palvelinasetukset' | 'kirjastot' | 'tehtavat' | 'sisalto' | 'laitteet' | 'tilastot';
	type Osio = AOsio | YOsio;
	// 1.3: Ilmoitukset (uutuudet puhelimeen ja etusivulle) profiilin osioiden perään.
	// 1.4: Suositukset ja yksityisyys (arviot, suositukset ja katseludata) Ilmoitusten perään.
	const A_OSIOT: AOsio[] = ['profiili', 'toisto', 'ilmoitukset', 'yksityisyys', 'laite', 'turvallisuus', 'perhe'];
	// beta.69: Live ensimmäisenä (toistot, käyttäjät ja datavirta yhdellä silmäyksellä).
	// 0.33.0: Tila (mitä palvelimella tapahtuu) ja Palvelimen asetukset (säädöt) ovat eri osiot.
	const Y_OSIOT: YOsio[] = ['live', 'tila', 'palvelinasetukset', 'kirjastot', 'tehtavat', 'sisalto', 'laitteet', 'tilastot'];
	const IKONIT: Record<Osio, string> = {
		profiili: 'user', toisto: 'play', ilmoitukset: 'bell', yksityisyys: 'kilpi', laite: 'tv', turvallisuus: 'lock', perhe: 'users',
		live: 'live', tila: 'palvelin', palvelinasetukset: 'saatimet', kirjastot: 'series', tehtavat: 'bug', sisalto: 'film', laitteet: 'download', tilastot: 'chart'
	};
	/** 0.19.0: Tila on jaettu osiin (alivalikko Tilan alla, palaute 7.12.2026). Ensimmäinen on oletus. */
	const TILA_KOHDAT = ['palvelin', 'liitannaiset', 'jftehtavat', 'loki', 'varmuuskopio', 'paivitykset'] as const;
	/** 0.33.0: palvelimen säädöt omana osionaan (ennen Tilan osia; vanhat osoitteet ohjataan tänne). */
	const PA_KOHDAT = ['osoite', 'palvelut', 'linkkikortit', 'ulkoasut', 'tekoaly', 'avustaja', 'tekstitykset', 'suoratv', 'matka', 'gpu', 'kirjautuminen', 'ominaisuudet'] as const;
	/** JarjestelmaAdmin näyttää nämä (muut ovat omia komponenttejaan). */
	const JA_KOHDAT: string[] = ['osoite', 'palvelut', 'tekstitykset', 'suoratv', 'gpu', 'kirjautuminen', 'ominaisuudet'];
	/** Osiot, jotka avautuvat aina yhteen osaansa (ei Kaikki-kohtaa: sivu olisi liian pitkä). */
	const yksiOsa = (o: Osio | null): boolean => o === 'tila' || o === 'palvelinasetukset';
	const kohtaUrl = (k: string, o: Osio = osio ?? 'tila'): string => `${osioUrl(o)}&kohta=${k}`;
	/** Vanhat ?osio=-arvot (beta.30–58) → uusi paikka (null = yleiskuva), 0.19.0: myös Tilan osa. */
	const VANHAT: Record<string, [Alue, Osio | null, string?]> = {
		yleiset: ['asetukset', null], omat: ['asetukset', null], soitin: ['asetukset', 'toisto'],
		profiilit: ['asetukset', 'perhe'], suoratv: ['yllapito', 'sisalto'], liitannaiset: ['yllapito', 'tila', 'liitannaiset'],
		jellyfin: ['yllapito', 'tila', 'jftehtavat'], palvelin: ['yllapito', 'tila', 'palvelin'], yllapito: ['yllapito', 'tehtavat']
	};
	/** Ankkurit (Matrix-ilmoitusten linkit, esim. #kanavalahteet) → osio. */
	const ANKKURIT: Record<string, [Alue, Osio, string?]> = {
		kanavalahteet: ['yllapito', 'sisalto', 'kanavalahteet'], vikailmoitukset: ['yllapito', 'tehtavat', 'vikailmoitukset'], toiveet: ['yllapito', 'tehtavat', 'toiveet'],
		televisiot: ['yllapito', 'laitteet', 'tv'], tilastot: ['yllapito', 'tilastot'], palvelin: ['yllapito', 'tila', 'palvelin'], kirjastot: ['yllapito', 'kirjastot'], live: ['yllapito', 'live'],
		laitteet: ['asetukset', 'perhe', 'laitteet'], profiilit: ['asetukset', 'perhe', 'profiilit'], kieli: ['asetukset', 'laite', 'kieli'], sovellus: ['asetukset', 'laite', 'sovellukset'],
		avaimet: ['asetukset', 'turvallisuus', 'avaimet']
	};
	const q = $derived(page.url.searchParams.get('osio') ?? '');

	function kohde(): [Alue, Osio | null, string?] | null {
		const h = page.url.hash.slice(1);
		if (q) {
			// 0.33.0: Tilasta Palvelimen asetuksiin siirtyneet osat (vanhat linkit ja kirjanmerkit).
			const vk = page.url.searchParams.get('kohta') ?? '';
			if (q === 'tila' && (PA_KOHDAT as readonly string[]).includes(vk)) return ['yllapito', 'palvelinasetukset', vk];
			if ((A_OSIOT as string[]).includes(q)) return alue === 'asetukset' ? null : ['asetukset', q as Osio];
			if ((Y_OSIOT as string[]).includes(q)) return alue === 'yllapito' ? null : ['yllapito', q as Osio];
			return VANHAT[q] ?? null;
		}
		return h && ANKKURIT[h] ? ANKKURIT[h] : null;
	}

	$effect(() => {
		// Vanhat osoitteet ja ankkurit uusiin. Ylläpidon osoite muulle kuin ylläpitäjälle → yleiskuva.
		const k = kohde();
		if (!k || !me) return;
		const [a, o, kk] = k;
		const h = page.url.hash;
		const url = a === 'yllapito' && !me.account.isAdmin ? '/asetukset' : `/${a}${o ? `?osio=${o}` : ''}${kk ? `&kohta=${kk}` : ''}${h}`;
		goto(url, { replaceState: true, noScroll: true });
	});

	const paaYllapito = $derived(!!me?.account.isAdmin && me.kind !== 'laite' && me.profile?.kind === 'owner');
	const yllapitoAuki = $derived(paaYllapito && adminReach === 'ok');
	const aOsiot = $derived<AOsio[]>(
		A_OSIOT.filter((o) =>
			o === 'profiili' || o === 'toisto' || o === 'ilmoitukset' || o === 'yksityisyys' ? !!profile : o === 'perhe' ? isOwner || manageDevices : true
		)
	);
	const yOsiot = $derived<YOsio[]>(yllapitoAuki ? Y_OSIOT : []);
	const osiot = $derived<Osio[]>(alue === 'asetukset' ? aOsiot : yOsiot);
	const osio = $derived<Osio | null>(osiot.includes(q as Osio) ? (q as Osio) : null);
	// Suora linkki ylläpitoon: odotetaan koetusta ennen kuin näytetään mitään.
	const odotetaan = $derived(alue === 'yllapito' && !!me?.account.isAdmin && adminReach === 'tuntematon');
	const osioNimi = (o: Osio): string =>
		(A_OSIOT as string[]).includes(o) ? t.asetukset.osiot[o as AOsio] : t.asetukset.yOsiot[o as YOsio];
	const osioUrl = (o: Osio): string => `/${(A_OSIOT as string[]).includes(o) ? 'asetukset' : 'yllapito'}?osio=${o}`;

	/** 0.20.0: osiot, joissa on useampi osa, saavat Tilan tapaan alivalikon (palaute 7.12.2026). Ensimmäinen on oletus. */
	type Osa = { id: string; nimi: string };
	const osa = (id: string, nimi?: string): Osa => ({ id, nimi: nimi ?? ts.osat[id as keyof typeof ts.osat] ?? id });
	const OSAT = $derived.by<Partial<Record<Osio, Osa[]>>>(() => {
		// 0.27.0: ladattavien sovellusten osa näkyy aina (laitteen tunnistus ja linkki kaikkiin sovelluksiin).
		const sovelluksia = true;
		return {
			laite: [osa('kieli'), osa('toisto'), ...(sovelluksia ? [osa('sovellukset')] : [])],
			turvallisuus: [
				osa('tili'),
				...(profile?.hasPin && me?.kind !== 'laite' ? [osa('avaimet')] : []),
				...(isOwner ? [osa('pin')] : [])
			],
			perhe: [
				...(isOwner ? [osa('profiilit')] : []),
				...(isOwner && session.photos ? [osa('kuvat')] : []),
				...(manageDevices || paaYllapito ? [osa('laitteet')] : []),
				...(yllapitoAuki ? [osa('kutsut')] : [])
			],
			tila: TILA_KOHDAT.map((k) => osa(k, ts.tilaKohdat[k])),
			palvelinasetukset: PA_KOHDAT.map((k) => osa(k, ts.tilaKohdat[k])),
			tehtavat: [
				osa('vikailmoitukset'),
				...(session.wishes ? [osa('toiveet')] : []),
				...(session.songWishes ? [osa('kappaletoiveet')] : []),
				...(session.radio ? [osa('radiolahteet')] : [])
			],
			sisalto: [osa('alkuteemat'), osa('kanavalahteet')],
			laitteet: [osa('tv'), osa('mobiili')]
		};
	});
	const osatNyt = $derived<Osa[]>(osio ? (OSAT[osio] ?? []) : []);
	// Tila avautuu ensimmäiseen osaansa (sivu olisi muuten liian pitkä); muut osiot näyttävät ilman ?kohta=-arvoa
	// kaikki osansa, ja alivalikon kohta rajaa näkymän yhteen osaan (vanhat linkit toimivat ennallaan).
	const kohta = $derived.by<string | null>(() => {
		if (!osio || osatNyt.length < 2) return null;
		const k = page.url.searchParams.get('kohta') ?? '';
		if (osatNyt.some((o) => o.id === k)) return k;
		return yksiOsa(osio) ? osatNyt[0].id : null;
	});
	/** Näytetäänkö osa (osiot ilman alivalikkoa näyttävät kaiken). */
	const nayta = (id: string): boolean => kohta === null || kohta === id;
	const osaNimi = (o: Osio, k: string): string => OSAT[o]?.find((x) => x.id === k)?.nimi ?? ts.tilaKohdat[k] ?? k;
	/** Aktiivisen osion pääkohdan painallus vetää alivalikon takaisin (ja avaa sen uudelleen). */
	let alivalikkoAuki = $state(true);
	function paakohta(e: MouseEvent, o: Osio): void {
		if (o === osio && (OSAT[o]?.length ?? 0) > 1) {
			e.preventDefault();
			alivalikkoAuki = !alivalikkoAuki;
		} else alivalikkoAuki = true;
	}

	$effect(() => {
		// Ankkuri (esim. #kanavalahteet) vierittyy näkyviin, kun sen osio on piirretty.
		const h = page.url.hash.slice(1);
		if (!h || !osio) return;
		tick().then(() => setTimeout(() => document.getElementById(h)?.scrollIntoView({ block: 'start' }), 300));
	});

	// ------------------------------------------------------------ yleiskuva: nykyiset arvot

	let avainMaara = $state<number | null>(null);
	let odottavat = $state<{ ilmoitukset: number; toiveet: number; radio: number; kanavat: number } | null>(null);

	$effect(() => {
		if (alue !== 'asetukset' || osio || !profile?.hasPin || me?.kind === 'laite') return;
		listaaAvaimet(profile.id).then((a) => (avainMaara = a.length)).catch(() => (avainMaara = null));
	});
	$effect(() => {
		if (alue === 'asetukset' && profile) soitin.load(profile.id);
	});
	$effect(() => {
		// Ylläpidon odottavat tehtävät (vain kun ylläpitorajapinta vastaa; beta.28 CrowdSec).
		if (alue !== 'yllapito' || !yllapitoAuki) return;
		Promise.all([
			get<BugReportList>('/api/admin/ilmoitukset?tila=avoimet').then((r) => (r.new ? r.new.vika + r.new.idea : (r.counts?.uusi ?? 0))).catch(() => 0),
			get<AdminWishList>('/api/admin/toiveet?tila=odottaa').then((r) => r.counts?.odottaa ?? 0).catch(() => 0),
			// 0.32.2: myös hyväksyntää odottavat radiolähteet (Tehtävät) sekä kanavalähteet ja kanavien jakopyynnöt (Sisältö).
			session.radio
				? get<{ counts?: Record<string, number> }>('/api/admin/radiolahteet?tila=odottaa').then((r) => r.counts?.odottaa ?? 0).catch(() => 0)
				: Promise.resolve(0),
			get<{ odottaa?: number; jaot?: { odottaa?: number } }>('/api/admin/kanavalahteet').then((r) => (r.odottaa ?? 0) + (r.jaot?.odottaa ?? 0)).catch(() => 0)
		]).then(([ilmoitukset, toiveet, radio, kanavat]) => (odottavat = { ilmoitukset, toiveet, radio, kanavat }));
	});

	// beta.69: Live-osion arvo yleiskuvaan (toistoja nyt, käyttäjiä paikalla); yksi haku yleiskuvaa avattaessa.
	let liveNyt = $state<{ toistot: number; kayttajat: number } | null>(null);
	$effect(() => {
		if (alue !== 'yllapito' || !yllapitoAuki || osio) return;
		get<LiveNyt>('/api/admin/live')
			.then((r) => (liveNyt = { toistot: r.nyt.toistot, kayttajat: r.nyt.kayttajat }))
			.catch(() => (liveNyt = null));
	});

	function laatuNimi(q: Quality): string {
		if (q === 'original') return t.player.qualityOriginal;
		if (q === '1080p') return t.player.quality1080;
		if (q === '720p') return t.player.quality720;
		if (q === '480p') return t.player.quality480;
		return t.player.qualityAuto;
	}

	function arvo(o: Osio): string {
		switch (o) {
			case 'profiili':
				return profile ? `${t.settings.theme}: ${t.settings.themes[profile.theme] ?? profile.theme}` : '';
			case 'toisto':
				return soitin.prefs ? `${t.soitin.subtitles}: ${t.soitin.modes[soitin.prefs.subtitleMode] ?? ''}` : t.asetukset.kuvaus.toisto;
			case 'ilmoitukset':
				return t.asetukset.kuvaus.ilmoitukset;
			case 'yksityisyys':
				return t.asetukset.kuvaus.yksityisyys;
			case 'laite':
				return `${KIELET.find((k) => k.koodi === locale)?.nimi ?? ''} · ${laatuNimi(getQuality('koti'))}`;
			case 'turvallisuus':
				if (!profile?.hasPin) return t.asetukset.eiPin;
				return avainMaara ? `${t.asetukset.pinKaytossa} · ${t.asetukset.avaimia(avainMaara)}` : t.asetukset.pinKaytossa;
			case 'perhe': {
				const osat: string[] = [];
				if (isOwner && profiles.length) osat.push(t.asetukset.profiileja(profiles.length));
				if (devices) osat.push(t.asetukset.televisioita(devices.length));
				return osat.join(' · ') || t.asetukset.kuvaus.perhe;
			}
			case 'tehtavat': {
				const n = (odottavat?.ilmoitukset ?? 0) + (odottavat?.toiveet ?? 0);
				return n ? t.asetukset.odottaa(n) : t.asetukset.yKuvaus.tehtavat;
			}
			case 'live':
				return liveNyt ? t.live.yleiskuva(liveNyt.toistot, liveNyt.kayttajat) : t.asetukset.yKuvaus.live;
			default:
				return t.asetukset.yKuvaus[o as YOsio];
		}
	}

	// ------------------------------------------------------------ haku

	type Osuma = { osio: Osio; nimi: string; sanat?: string; kohta?: string };
	const HAKEMISTO = $derived<Osuma[]>([
		{ osio: 'profiili', nimi: t.settings.skin, sanat: 'ulkoasu skin look layout asettelu sivupalkki sidebar' },
		{ osio: 'profiili', nimi: t.settings.theme, sanat: 'teema theme väri color tumma vaalea dark light' },
		{ osio: 'profiili', nimi: t.settings.pictureThemes, sanat: 'maisema landscape' },
		{ osio: 'profiili', nimi: t.settings.accent, sanat: 'korostus accent' },
		{ osio: 'profiili', nimi: t.settings.textSize, sanat: 'teksti fontti font koko size' },
		{ osio: 'profiili', nimi: t.settings.density, sanat: 'tiheys density kortit cards' },
		{ osio: 'profiili', nimi: t.asetukset.etusivu, sanat: 'etusivu home rivit rows' },
		{ osio: 'toisto', nimi: t.soitin.audio, sanat: 'ääni audio kieli language dubbaus' },
		{ osio: 'toisto', nimi: t.soitin.subtitles, sanat: 'tekstitys subtitles kieli language' },
		{ osio: 'toisto', nimi: t.soitin.appearance, sanat: 'tekstitys subtitles koko size väri color tausta' },
		{ osio: 'toisto', nimi: t.soitin.next, sanat: 'seuraava jakso next episode autoplay' },
		{ osio: 'toisto', nimi: t.soitin.skipping, sanat: 'mainos ads alkutunnus intro ohita skip' },
		{ osio: 'toisto', nimi: t.alkuteema.title, sanat: 'alkuteema intro tunnus' },
		{ osio: 'ilmoitukset', nimi: t.uutuudet.mista, sanat: 'ilmoitus ilmoitukset notification uutuus uutuudet uusi new puhelin phone elokuva sarja jakso' },
		{ osio: 'ilmoitukset', nimi: t.uutuudet.hiljainen, sanat: 'hiljainen quiet yö night' },
		{ osio: 'ilmoitukset', nimi: t.uutuudet.rivi, sanat: 'etusivu home rivi row uutta new' },
		{ osio: 'yksityisyys', nimi: t.yksityisyys.keruuPois, sanat: 'yksityisyys privacy keruu tilastot statistics katseludata viewing data seuranta tracking' },
		{ osio: 'yksityisyys', nimi: t.yksityisyys.poista, sanat: 'poista delete nollaa reset historia history katseluhistoria' },
		{ osio: 'yksityisyys', nimi: t.suositukset.sinulle, sanat: 'suositukset recommendations arvio rating peukku thumb sinulle koska tykkäsit' },
		{ osio: 'laite', kohta: 'kieli', nimi: t.kieli.label, sanat: 'kieli language språk sprache' },
		{ osio: 'laite', kohta: 'sovellukset', nimi: t.asetukset.sovellus, sanat: 'android sovellus app apk lataa download puhelin phone tabletti mac windows linux tietokone computer televisio tv samsung sailfish ladattava' },
		{ osio: 'laite', kohta: 'toisto', nimi: t.soitin.quality, sanat: 'laatu quality 4k 1080p 720p hdr kaista' },
		{ osio: 'turvallisuus', kohta: 'avaimet', nimi: t.avain.title, sanat: 'face id touch id sormenjälki fingerprint biometria passkey pääsyavain' },
		{ osio: 'turvallisuus', kohta: 'pin', nimi: t.settings.changePin, sanat: 'pin koodi code' },
		{ osio: 'turvallisuus', kohta: 'tili', nimi: t.nav.logout, sanat: 'kirjaudu ulos logout sign out tili account' },
		{ osio: 'perhe', kohta: 'profiilit', nimi: t.settings.profiles, sanat: 'profiili profile lapsi child ikäraja' },
		{ osio: 'perhe', kohta: 'kuvat', nimi: t.kuvat.asetukset.title, sanat: 'kuvat photos immich valokuvat albumi album avain key' },
		{ osio: 'perhe', kohta: 'laitteet', nimi: ts.osat.laitteet, sanat: 'televisio tv laite device kioski kiosk' },
		{ osio: 'perhe', kohta: 'laitteet', nimi: t.devices.pairWithCode, sanat: 'liitä koodi pair code' },
		{ osio: 'tila', kohta: 'palvelin', nimi: t.settings.server, sanat: 'jellyfin mediamoottori engine palvelin server skannaa scan kirjasto library versio' },
		{ osio: 'palvelinasetukset', kohta: 'osoite', nimi: ts.adm.address, sanat: 'osoite address url verkkotunnus domain https varmenne certificate reuna edge etäkäyttö remote' },
		{ osio: 'palvelinasetukset', kohta: 'palvelut', nimi: ts.adm.services, sanat: 'sonarr radarr seerr overseerr jellyseerr romm pelit games immich kuvat photos valokuvat api-avain api key avain lataus download toive request' },
		{ osio: 'palvelinasetukset', kohta: 'tekoaly', nimi: ts.ai.title, sanat: 'tekoäly ai malli model haku search merkitys meaning llama poista remove' },
		{ osio: 'palvelinasetukset', kohta: 'avustaja', nimi: ts.avustaja.title, sanat: 'avustaja assistant tekoäly ai mcp claude chatgpt open webui skill taito projekti project tunniste token asennus install' },
		{ osio: 'palvelinasetukset', kohta: 'ulkoasut', nimi: ts.ulkoasut.title, sanat: 'ulkoasu skin look teema theme modi mod pakota force css' },
		{ osio: 'palvelinasetukset', kohta: 'linkkikortit', nimi: ts.kortit.title, sanat: 'linkki link kortti card palvelu service kuvake icon väri color sovellusvalikko apps menu home assistant' },
		{ osio: 'palvelinasetukset', kohta: 'tekstitykset', nimi: ts.adm.subs, sanat: 'opensubtitles tekstitys subtitles haku search käyttäjätunnus username salasana password' },
		{ osio: 'palvelinasetukset', kohta: 'matka', nimi: t.matkaAdmin.otsikko, sanat: 'offline matka travel lataus download iphone sailfish mp4 matkaversio' },
		{ osio: 'palvelinasetukset', kohta: 'suoratv', nimi: ts.adm.dvr, sanat: 'suora tv live tv kanava channel m3u xmltv opas guide viritin tuner hdhomerun tallennus recording dvr esimerkkikanava ebs' },
		{ osio: 'palvelinasetukset', kohta: 'suoratv', nimi: t.suoratvAsetukset.server, sanat: 'viritin tuner opas guide tallenteet recordings' },
		{ osio: 'palvelinasetukset', kohta: 'gpu', nimi: ts.adm.gpu, sanat: 'näytönohjain gpu nvidia intel quicksync qsv vaapi nvenc laitteisto hardware muunnos transcoding kiihdytys acceleration' },
		{ osio: 'palvelinasetukset', kohta: 'kirjautuminen', nimi: ts.adm.login, sanat: 'kirjautuminen login sso oidc openid authentik keycloak ryhmä group client id secret' },
		{ osio: 'palvelinasetukset', kohta: 'ominaisuudet', nimi: ts.adm.features, sanat: 'ominaisuudet features chromecast lataus download tv-sovellus tv app puhelinsovellus mobile app linkki link kytkin switch' },
		{ osio: 'tila', kohta: 'liitannaiset', nimi: t.liitannaiset.title, sanat: 'palvelut services liitännäiset plugins integrations chromecast api-avain jellyfin avain key' },
		{ osio: 'tila', kohta: 'jftehtavat', nimi: t.tehtavat.title, sanat: 'tehtävät tasks ajastettu scheduled jellyfin moottori engine skannaus kuvat images' },
		{ osio: 'tila', kohta: 'loki', nimi: ts.loki.title, sanat: 'loki log lokit logs virhe error varoitus warning diagnostiikka diagnostics vianetsintä troubleshooting jellyfin ffmpeg' },
		{ osio: 'tila', kohta: 'varmuuskopio', nimi: ts.varmuus.title, sanat: 'varmuuskopio backup palautus restore tietokanta database avaimet keys kopio lataa download' },
		{ osio: 'tila', kohta: 'paivitykset', nimi: ts.upd.title, sanat: 'päivitys päivitykset update updates versio version uusin newest github asennus install varmuuskopio backup' },
		{ osio: 'kirjastot', nimi: t.asetukset.yOsiot.kirjastot, sanat: 'kirjasto library kansio folder levy disk elokuvat sarjat kotivideot jako share' },
		{ osio: 'tehtavat', kohta: 'vikailmoitukset', nimi: t.asetukset.yKuvaus.tehtavat, sanat: 'vikailmoitus bug toive wish idea kehitysidea' },
		{ osio: 'sisalto', kohta: 'alkuteemat', nimi: t.alkuteemaAdmin.title, sanat: 'alkuteema intro tiedote notice' },
		{ osio: 'sisalto', kohta: 'kanavalahteet', nimi: t.kanavalahteet.title, sanat: 'kanava channel lähde source jako share' },
		{ osio: 'laitteet', kohta: 'tv', nimi: t.asetukset.yKuvaus.laitteet, sanat: 'jakelu distribution päivitys update apk puhelin phone tv' },
		{ osio: 'tilastot', nimi: t.stats.title, sanat: 'tilastot statistics katselu views historia' },
		{ osio: 'live', nimi: t.live.title, sanat: 'live nyt now toisto playback käyttäjät users online paikalla datavirta data kaista bandwidth' }
	]);
	let haku = $state('');
	const normi = (s: string) => s.toLocaleLowerCase().normalize('NFKC');
	const osumaUrl = (h: Osuma): string => (h.kohta ? kohtaUrl(h.kohta, h.osio) : osioUrl(h.osio));
	/** 0.19.0: hakutuloksesta avattu kohta korostetaan ja vieritetään näkyviin, kun sivu on latautunut. */
	let korosta = $state<string | null>(null);
	function avaaOsuma(h: Osuma): void {
		korosta = h.nimi;
		haku = '';
	}
	$effect(() => {
		const nimi = korosta;
		void page.url.href;
		if (!nimi) return;
		let kierros = 0;
		const etsi = () => {
			const n = normi(nimi);
			const el = Array.from(document.querySelectorAll<HTMLElement>('.sisalto h2, .sisalto h3, .sisalto label, .sisalto dt, .sisalto strong'))
				.find((e) => normi(e.textContent ?? '').includes(n));
			if (el) {
				el.scrollIntoView({ block: 'center', behavior: 'smooth' });
				el.classList.add('hakukorostus');
				setTimeout(() => el.classList.remove('hakukorostus'), 2400);
				korosta = null;
			} else if (++kierros < 30) {
				ajastin = setTimeout(etsi, 100);
			} else {
				korosta = null;
			}
		};
		let ajastin = setTimeout(etsi, 50);
		return () => clearTimeout(ajastin);
	});
	const osumat = $derived.by<Osuma[]>(() => {
		const sanat = normi(haku).split(/\s+/).filter(Boolean);
		if (!sanat.length) return [];
		const saatavilla = new Set<Osio>([...aOsiot, ...yOsiot]);
		return HAKEMISTO.filter((h) => saatavilla.has(h.osio)).filter((h) => {
			const teksti = normi(`${h.nimi} ${osioNimi(h.osio)} ${h.sanat ?? ''}`);
			return sanat.every((s) => teksti.includes(s));
		}).slice(0, 12);
	});

	let notice = $state('');
	let noticeTimer: ReturnType<typeof setTimeout> | undefined;

	$effect(() => {
		// Ilmoitus häviää itsestään; uusi ilmoitus aloittaa ajan alusta.
		if (!notice) return;
		clearTimeout(noticeTimer);
		noticeTimer = setTimeout(() => (notice = ''), 3500);
		return () => clearTimeout(noticeTimer);
	});
	let prefsBusy = $state(false);
	let scanBusy = $state(false);

	// ------------------------------------------------------------ omat asetukset

	// beta.45: ulkoasu (oma teema, tekstin koko, tiheys). Tallentuu heti kuten teema.
	const ilme = $derived<Appearance>(profile?.appearance ?? OLETUS);
	const omaVari = $derived(!KOROSTUKSET.some(([, hex]) => hex === ilme.accent));

	async function setPrefs(changes: { theme?: Theme; appearance?: Partial<Appearance> }): Promise<void> {
		prefsBusy = true;
		try {
			session.set(await patch<Me>('/api/me/prefs', changes));
		} finally {
			prefsBusy = false;
		}
	}

	// ------------------------------------------------------------ profiilit (pääprofiili)

	async function loadProfiles(): Promise<void> {
		profiles = (await get<{ profiles: Profile[] }>('/api/profiles')).profiles;
	}

	$effect(() => {
		if (isOwner) loadProfiles();
	});

	function verifyOwner(force = false): Promise<boolean> {
		if (session.me?.pinFresh && !force) return Promise.resolve(true);
		return new Promise((resolve) => (pinPrompt = resolve));
	}

	function finishPrompt(ok: boolean): void {
		pinPrompt?.(ok);
		pinPrompt = null;
	}

	/** Suorittaa pääprofiilin tuoretta PIN-koodia vaativan toimen; kysyy PIN-koodin tarvittaessa. */
	async function guarded(fn: () => Promise<unknown>): Promise<string | null> {
		if (!(await verifyOwner())) return t.pin.verifyOwner;
		for (let attempt = 0; attempt < 2; attempt++) {
			try {
				await fn();
				return null;
			} catch (e) {
				if (e instanceof ApiError && e.code === 'pin_required' && attempt === 0) {
					if (await verifyOwner(true)) continue;
					return t.pin.verifyOwner;
				}
				if (e instanceof ApiError && typeof e.data?.message === 'string') return e.data.message;
				return t.app.offline;
			}
		}
		return t.pin.verifyOwner;
	}

	async function openEditor(p: Profile | null): Promise<void> {
		if (await verifyOwner()) editing = { profile: p };
	}

	function saveProfile(p: Profile | null) {
		return (input: ProfileInput) =>
			guarded(async () => {
				if (p) await patch(`/api/profiles/${p.id}`, input);
				else await post('/api/profiles', input);
				await loadProfiles();
				if (p && p.id === profile?.id) await session.refresh();
				notice = t.settings.saved;
			});
	}

	/** Profiilikuvan lähetys tai poisto (null). */
	async function sendAvatar(p: Profile, blob: Blob | null): Promise<void> {
		if (blob) await putBlob(`/api/profiles/${p.id}/avatar`, blob);
		else await del(`/api/profiles/${p.id}/avatar`);
	}

	/** Oma kuva: aikuinen ja pääprofiili vaihtavat omansa ilman PIN-koodia. */
	async function uploadOwn(blob: Blob | null): Promise<string | null> {
		const p = profile;
		if (!p) return null;
		try {
			await sendAvatar(p, blob);
			await session.refresh();
			if (isOwner) await loadProfiles();
			if (blob) notice = t.settings.avatarSaved;
			return null;
		} catch (e) {
			if (e instanceof ApiError && typeof e.data?.message === 'string') return e.data.message;
			return t.app.offline;
		}
	}

	/** Toisen profiilin kuva pääprofiilista (tuore PIN). */
	function avatarFor(p: Profile) {
		return (blob: Blob | null) =>
			guarded(async () => {
				await sendAvatar(p, blob);
				await loadProfiles();
				if (editing?.profile?.id === p.id) editing = { profile: profiles.find((x) => x.id === p.id) ?? null };
				if (p.id === profile?.id) await session.refresh();
				if (blob) notice = t.settings.avatarSaved;
			});
	}

	function removeProfile(p: Profile) {
		return () =>
			guarded(async () => {
				await del(`/api/profiles/${p.id}`);
				await loadProfiles();
			});
	}

	function clearProfilePin(p: Profile) {
		return () =>
			guarded(async () => {
				await post(`/api/profiles/${p.id}/pin`, { pin: null });
				await loadProfiles();
				if (editing?.profile?.id === p.id) editing = { profile: profiles.find((x) => x.id === p.id) ?? null };
			});
	}

	async function setProfilePin(pin: string): Promise<string | null> {
		const target = pinFor;
		if (!target) return null;
		const problem = await guarded(async () => {
			await post(`/api/profiles/${target.id}/pin`, { pin });
			await loadProfiles();
		});
		if (!problem && editing?.profile?.id === target.id) editing = { profile: profiles.find((x) => x.id === target.id) ?? null };
		return problem;
	}

	async function changeOwnerPin(pin: string): Promise<string | null> {
		return guarded(async () => {
			session.set(await post<Me>(`/api/profiles/${session.me?.ownerId}/pin`, { pin }));
			notice = t.pin.saved;
		});
	}

	function describe(p: Profile): string {
		const parts: string[] = [t.settings.kinds[p.kind]];
		if (p.kind !== 'owner') parts.push(p.maxRating ? t.settings.ratings[p.maxRating] : t.settings.ratings.none);
		if (p.hasPin && p.kind !== 'owner') parts.push(t.picker.withPin);
		return parts.join(', ');
	}

	// ------------------------------------------------------------ palvelin (ylläpitäjä)

	async function loadStatus(): Promise<void> {
		try {
			status = await get<AdminStatus>('/api/admin/status');
			adminReach = 'ok';
		} catch (e) {
			status = null;
			// Traefikin esto (ei JSONia) = ei kotiverkossa eikä meshissä. Ytimen omat virheet ovat JSONia.
			if (e instanceof ApiError && e.status === 403 && e.data === null) adminReach = 'sisaverkko';
		}
	}

	$effect(() => {
		if (!me?.account.isAdmin) return;
		loadStatus();
		// Kodin ulkopuolella ei toisteta 15 s välein; sama polku 5 min välein riittää huomaamaan
		// siirtymisen kotiverkkoon, eikä yksi polku täytä CrowdSecin ehtoa (eri polkuja).
		let tick = 0;
		const timer = setInterval(() => {
			tick++;
			if (adminReach !== 'sisaverkko' || tick % 20 === 0) loadStatus();
		}, 15_000);
		return () => clearInterval(timer);
	});

	async function scan(): Promise<void> {
		scanBusy = true;
		try {
			await post('/api/admin/scan');
			notice = t.settings.scanStarted;
			await loadStatus();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'reauth_required') login('/asetukset', true);
			else notice = t.app.offline;
		} finally {
			scanBusy = false;
		}
	}

	// ------------------------------------------------------------ laitteet (beta.10)

	// Laitteita hallitaan aikuisen profiililla selaimessa (poisto vain vähentää pääsyä).
	const manageDevices = $derived(!!profile && profile.kind !== 'child' && me?.kind !== 'laite');
	let devices = $state<Device[] | null>(null);
	let devicesBusy = $state(false);
	// beta.52: Liitetyt laitteet päivittyy, kun oma lista muuttuu (ja päinvastoin).
	let laitteetVersio = $state(0);

	async function loadDevices(): Promise<void> {
		try {
			devices = (await get<{ devices: Device[] }>('/api/laitteet')).devices;
		} catch {
			devices = [];
		}
	}

	$effect(() => {
		if (manageDevices) loadDevices();
	});

	function shortDate(iso: string): string {
		return new Date(iso).toLocaleDateString(dateLocale, { day: 'numeric', month: 'numeric', year: 'numeric' });
	}

	async function removeDevice(d: Device | null): Promise<void> {
		if (!confirm(d ? t.devices.removeConfirm(d.name) : t.devices.removeAllConfirm)) return;
		devicesBusy = true;
		try {
			await del(d ? `/api/laitteet/${d.id}` : '/api/laitteet');
			notice = t.devices.removed;
			await loadDevices();
			laitteetVersio++;
		} catch {
			notice = t.app.offline;
		} finally {
			devicesBusy = false;
		}
	}

	// beta.55: "Salli aina" -luvan peruminen (vain oman television; kysely palaa tilille).
	async function peruLupa(d: Device, tili: string): Promise<void> {
		devicesBusy = true;
		try {
			await del(`/api/laitteet/${d.id}/luvat/${tili}`);
			await loadDevices();
		} catch {
			notice = t.app.offline;
		} finally {
			devicesBusy = false;
		}
	}

	// beta.52: oman television kioskitila (vain pääprofiili) ja liittäminen koodilla asetuksista.
	async function kioski(d: Device, paalla: boolean): Promise<void> {
		if (paalla && !confirm(t.devices.kioskConfirm(d.name))) return;
		devicesBusy = true;
		try {
			await post(`/api/laitteet/${d.id}/kioski`, { paalla });
			notice = paalla ? t.devices.kioskOnDone(d.name) : t.devices.kioskOffDone(d.name);
			await loadDevices();
			laitteetVersio++;
		} catch (e) {
			notice = e instanceof ApiError && typeof e.data?.message === 'string' ? (e.data.message as string) : t.app.offline;
		} finally {
			devicesBusy = false;
		}
	}

	let liitaKoodi = $state('');
	function liitaKoodilla(e: SubmitEvent): void {
		e.preventDefault();
		const c = liitaKoodi.trim();
		if (c) goto(`/liita?koodi=${encodeURIComponent(c)}`);
	}

	async function logout(): Promise<void> {
		// 0.23.0: puhelinsovelluksessa uloskirjautuminen päättää myös laitteen istunnon (sovellus hoitaa).
		if (androidille({ t: 'ulos' })) return;
		try {
			const r = await post<{ redirect: string }>('/auth/logout');
			location.href = r.redirect || '/';
		} catch {
			location.href = '/';
		}
	}

	// 0.37.0: ulkoasut.
	function ulkoasuNimi(m: UlkoasuManifest): string {
		return m.oma ? ulkoasuTeksti(m.nimi, locale) : (t.settings.skins[m.id] ?? m.id);
	}
	function ulkoasuKuvaus(m: UlkoasuManifest): string {
		return m.oma ? ulkoasuTeksti(m.kuvaus, locale) || t.settings.skinCustom : (t.settings.skinDescriptions[m.id] ?? '');
	}
	const ulkoasuValittu = $derived(ilme.skin ?? 'deplex');
	const ulkoasuNyt = $derived(kaikkiUlkoasut().find((m) => m.id === ulkoasu.id));
</script>

<svelte:head>
	<title>{alue === 'yllapito' ? t.asetukset.yllapito : t.settings.title} – {session.appName}</title>
</svelte:head>

{#snippet hakutulokset()}
	<ul class="lista" data-hakutulokset>
		{#each osumat as h (h.osio + (h.kohta ?? '') + h.nimi)}
			<li>
				<a href={osumaUrl(h)} onclick={() => avaaOsuma(h)} data-sveltekit-noscroll data-osuma-kohta={h.kohta}>
					<Icon name={IKONIT[h.osio]} /><span><strong>{h.nimi}</strong><span class="arvo">{osioNimi(h.osio)}{#if h.kohta}{` › ${osaNimi(h.osio, h.kohta)}`}{/if}</span></span><Icon name="chevronRight" />
				</a>
			</li>
		{:else}
			<li class="tyhja muted">{t.asetukset.hakuEiTuloksia}</li>
		{/each}
	</ul>
{/snippet}

{#snippet hakukentta()}
	<label class="haku">
		<Icon name="search" />
		<input type="search" placeholder={t.asetukset.haku} aria-label={t.asetukset.haku} bind:value={haku} data-asetushaku />
	</label>
{/snippet}

<div class="page asetukset" class:auki={!!osio}>
	<!-- beta.59: sivupalkki tietokoneella; puhelimessa yleiskuva → osio → takaisin. -->
	<aside class="sivupalkki" aria-label={alue === 'yllapito' ? t.asetukset.yllapitoValikko : t.asetukset.valikko}>
		<a class="otsikko title-font" href={`/${alue}`} data-sveltekit-noscroll>{alue === 'yllapito' ? t.asetukset.yllapito : t.settings.title}</a>
		{@render hakukentta()}
		<nav>
			{#each osiot as o (o)}
				<a
					href={osioUrl(o)}
					aria-current={osio === o ? 'page' : undefined}
					aria-expanded={(OSAT[o]?.length ?? 0) > 1 ? osio === o && alivalikkoAuki : undefined}
					onclick={(e) => paakohta(e, o)}
					data-osio={o}
					data-sveltekit-noscroll
				>
					<Icon name={IKONIT[o]} />{osioNimi(o)}
					{#if o === 'tehtavat' && odottavat && odottavat.ilmoitukset + odottavat.toiveet + odottavat.radio > 0}
						<span class="merkki" data-odottaa>{odottavat.ilmoitukset + odottavat.toiveet + odottavat.radio}</span>
					{/if}
					{#if o === 'sisalto' && odottavat && odottavat.kanavat > 0}
						<span class="merkki" data-odottaa-sisalto>{odottavat.kanavat}</span>
					{/if}
				</a>
				{#if o === osio && osatNyt.length > 1 && alivalikkoAuki}
					<!-- 0.19.0: Tilan osat alivalikkona sisennettyinä; 0.20.0: kaikki osiot, joissa on useampi osa. -->
					<div class="alivalikko" role="group" aria-label={o === 'tila' ? ts.tilaKohdatOtsikko : ts.osatOtsikko} data-tila-kohdat={o === 'tila' ? '' : undefined} data-osat={o}>
						{#if !yksiOsa(o)}
							<a href={osioUrl(o)} aria-current={kohta === null ? 'page' : undefined} data-kohta="" data-sveltekit-noscroll>{ts.osatKaikki}</a>
						{/if}
						{#each osatNyt as k (k.id)}
							<a href={kohtaUrl(k.id, o)} aria-current={kohta === k.id ? 'page' : undefined} data-kohta={k.id} data-sveltekit-noscroll>{k.nimi}</a>
						{/each}
					</div>
				{/if}
			{/each}
		</nav>
		{#if alue === 'asetukset' && yllapitoAuki}
			<a class="toinen" href="/yllapito" data-avaa-yllapito><Icon name="palvelin" />{t.asetukset.yllapito}</a>
		{:else if alue === 'yllapito'}
			<a class="toinen" href="/asetukset"><Icon name="settings" />{t.settings.title}</a>
		{/if}
	</aside>

	<div class="sisalto">
		{#if odotetaan}
			<p class="muted">{t.app.loading}</p>
		{:else if alue === 'yllapito' && !me?.account.isAdmin}
			<p class="muted">{t.asetukset.yllapitoVaatii}</p>
		{:else if alue === 'yllapito' && adminReach === 'sisaverkko'}
			<p class="muted" data-testid="yllapito-sisaverkko">{t.settings.adminInternalOnly}</p>
		{:else if alue === 'yllapito' && !paaYllapito}
			<p class="muted" data-testid="yllapito-paaprofiili">{t.asetukset.yllapitoVaatii}</p>
		{:else if haku.trim() && osio}
			<!-- 0.19.0: haku toimii myös osion ollessa auki (sivupalkin kenttä). -->
			<h1 class="title-font">{ts.hakutulokset}</h1>
			{@render hakutulokset()}
		{:else if !osio}
			<!-- Yleiskuva: osiot nykyisine arvoineen; haku yläreunassa. -->
			<h1 class="title-font">{alue === 'yllapito' ? t.asetukset.yllapito : t.settings.title}</h1>
			<div class="haku-ylakulma">{@render hakukentta()}</div>
			{#if haku.trim()}
				{@render hakutulokset()}
			{:else}
				<ul class="lista" data-yleiskuva>
					{#each osiot as o (o)}
						<li><a href={osioUrl(o)} data-yleiskuva-osio={o}><Icon name={IKONIT[o]} /><span><strong>{osioNimi(o)}</strong><span class="arvo">{arvo(o)}</span></span><Icon name="chevronRight" /></a></li>
					{/each}
				</ul>
				{#if alue === 'asetukset' && yllapitoAuki}
					<ul class="lista"><li><a href="/yllapito" data-avaa-yllapito><Icon name="palvelin" /><span><strong>{t.asetukset.yllapito}</strong><span class="arvo">{t.asetukset.yKuvaus.tila}</span></span><Icon name="chevronRight" /></a></li></ul>
				{/if}
				<!-- 1.10.2 (päätös 7.12.2026): ylläpidosta suoraan asetuksiin myös puhelimella (sivupalkki ei näy kapealla). -->
				{#if alue === 'yllapito'}
					<ul class="lista"><li><a href="/asetukset" data-avaa-asetukset><Icon name="settings" /><span><strong>{t.settings.title}</strong><span class="arvo">{t.asetukset.aKuvaus}</span></span><Icon name="chevronRight" /></a></li></ul>
				{/if}
				{#if alue === 'asetukset' && me?.account.isAdmin && adminReach === 'sisaverkko'}
					<p class="muted small" data-testid="yllapito-sisaverkko">{t.settings.adminInternalOnly}</p>
				{/if}
			{/if}
		{:else}
			<a class="takaisin" href={`/${alue}`} data-sveltekit-noscroll><Icon name="back" />{alue === 'yllapito' ? t.asetukset.yllapito : t.asetukset.takaisin}</a>
			<header class="osio-otsikko">
				<h1 class="title-font"><Icon name={IKONIT[osio]} />{osioNimi(osio)}</h1>
				{#if osio === 'profiili' || osio === 'toisto' || osio === 'ilmoitukset' || osio === 'yksityisyys' || osio === 'turvallisuus'}
					<p class="laajuus" data-laajuus>{t.asetukset.laajuus.profiili}</p>
				{:else if osio === 'laite'}
					<p class="laajuus" data-laajuus>{t.asetukset.laajuus.laite}</p>
				{:else}
					<p class="laajuus" data-laajuus>{t.asetukset.laajuus.talous}</p>
				{/if}
			</header>

			{#if osatNyt.length > 1}
				<!-- 0.19.0: puhelimessa sivupalkki ei näy: osat rivinä otsikon alla (0.20.0: kaikki osiot). -->
				<nav class="kohdat-rivi" aria-label={osio === 'tila' ? ts.tilaKohdatOtsikko : ts.osatOtsikko} data-kohdat-rivi>
					{#if !yksiOsa(osio)}
						<a href={osioUrl(osio)} aria-current={kohta === null ? 'page' : undefined} data-sveltekit-noscroll>{ts.osatKaikki}</a>
					{/if}
					{#each osatNyt as k (k.id)}
						<a href={kohtaUrl(k.id)} aria-current={kohta === k.id ? 'page' : undefined} data-sveltekit-noscroll>{k.nimi}</a>
					{/each}
				</nav>
			{/if}

			{#if osio === 'profiili' && profile}
			<section aria-label={t.settings.profile} data-osa="ulkoasu">
				<div class="who">
					<Avatar name={profile.name} color={profile.avatarColor} image={profile.avatar} size="3rem" />
					<p><strong>{profile.name}</strong><br /><span class="muted">{t.settings.kinds[profile.kind]}</span></p>
				</div>
				{#if profile.kind !== 'child'}
					<AvatarUpload image={profile.avatar} upload={uploadOwn} />
				{/if}

				<fieldset data-ulkoasut>
					<legend>{t.settings.skin}</legend>
					{#if ulkoasu.pakotettu && ulkoasuNyt}
						<p class="muted" data-ulkoasu-pakotettu>{t.settings.skinForced(ulkoasuNimi(ulkoasuNyt))}</p>
					{:else}
						<p class="muted small">{t.settings.skinHint}</p>
						<div class="ulkoasut" role="radiogroup" aria-label={t.settings.skin}>
							{#each kaikkiUlkoasut() as m (m.id)}
								<button
									type="button"
									role="radio"
									class="ulkoasu"
									aria-checked={ulkoasuValittu === m.id}
									data-ulkoasu-valinta={m.id}
									disabled={prefsBusy}
									style:--u-tausta={m.varit.tausta ?? '#070c16'}
									style:--u-pinta={m.varit.pinta2 ?? '#16233b'}
									style:--u-korostus={m.varit.korostus ?? '#e0bc68'}
									style:--u-teksti={m.varit.teksti ?? '#eef2f6'}
									onclick={() => setPrefs({ appearance: { skin: m.id } })}
								>
									<span class="u-nayte" class:sivu={m.asettelu.navigaatio === 'sivu'} class:vaaka={m.asettelu.kortit === 'vaaka'} class:kehys={m.asettelu.nosto === 'kehys'} aria-hidden="true">
										<span class="u-palkki"></span>
										<span class="u-nosto"><span class="u-nappi"></span></span>
										<span class="u-kortit"><span></span><span></span><span></span><span></span></span>
									</span>
									<span class="u-nimi">{ulkoasuNimi(m)}</span>
									<span class="u-kuvaus">{ulkoasuKuvaus(m)}</span>
								</button>
							{/each}
						</div>
					{/if}
				</fieldset>

				{#if ulkoasu.id !== 'deplex' && ulkoasuNyt}
					<p class="muted small" data-ulkoasu-varit>{t.settings.skinColorsFrom(ulkoasuNimi(ulkoasuNyt))}</p>
				{:else}
				<fieldset>
					<legend>{t.settings.theme}</legend>
					<div class="themes" role="radiogroup" aria-label={t.settings.theme}>
						{#each THEMES as th (th)}
							<button
								type="button"
								role="radio"
								aria-checked={profile.theme === th}
								class="theme"
								data-preview={th}
								style:--oma={th === 'oma' ? luettavaKorostus(ilme.accent, ilme.base === 'light') : undefined}
								disabled={prefsBusy}
								onclick={() => setPrefs({ theme: th })}
							>
								<span class="sample" aria-hidden="true"><span class="line"></span></span>
								<span>{t.settings.themes[th]}</span>
							</button>
						{/each}
					</div>
					<p class="ryhma" id="kuvateemat-otsikko">{t.settings.pictureThemes}</p>
					<div class="themes" role="radiogroup" aria-labelledby="kuvateemat-otsikko" data-kuvateemat>
						{#each KUVATEEMAT as th (th)}
							<button
								type="button"
								role="radio"
								aria-checked={profile.theme === th}
								class="theme kuva"
								data-preview={th}
								style:--esik-maisema={`var(--maisema-${th})`}
								style:--esik-taivas={`var(--taivas-${th})`}
								style:--esik-korostus={`var(--korostus-${th})`}
								disabled={prefsBusy}
								onclick={() => setPrefs({ theme: th })}
							>
								<span class="sample" aria-hidden="true"><span class="line"></span></span>
								<span>{t.settings.themes[th]}</span>
							</button>
						{/each}
					</div>
				</fieldset>

				{#if profile.theme === 'oma'}
					<fieldset data-oma-teema>
						<legend>{t.settings.accent}</legend>
						<div class="accents" role="radiogroup" aria-label={t.settings.accent}>
							{#each KOROSTUKSET as [nimi, hex] (nimi)}
								<button
									type="button"
									role="radio"
									class="accent"
									style:--c={hex}
									aria-checked={ilme.accent === hex}
									aria-label={t.settings.accents[nimi]}
									title={t.settings.accents[nimi]}
									data-korostus={nimi}
									disabled={prefsBusy}
									onclick={() => setPrefs({ appearance: { accent: hex } })}
								></button>
							{/each}
							<label class="accent custom" class:checked={omaVari} style:--c={ilme.accent} title={t.settings.accentCustom}>
								<input
									type="color"
									value={ilme.accent}
									aria-label={t.settings.accentCustom}
									data-oma-vari
									disabled={prefsBusy}
									onchange={(e) => setPrefs({ appearance: { accent: e.currentTarget.value } })}
								/>
								<span aria-hidden="true">+</span>
							</label>
						</div>
						<p class="muted small">{t.settings.accentHint}</p>
					</fieldset>
					<fieldset>
						<legend>{t.settings.base}</legend>
						<div class="chips" role="radiogroup" aria-label={t.settings.base}>
							{#each POHJAT as b (b)}
								<button type="button" role="radio" class="chip" aria-checked={ilme.base === b} data-pohja={b} disabled={prefsBusy}
									onclick={() => setPrefs({ appearance: { base: b } })}>{t.settings.bases[b]}</button>
							{/each}
						</div>
					</fieldset>
				{/if}
				{/if}

				<fieldset>
					<legend>{t.settings.textSize}</legend>
					<div class="chips" role="radiogroup" aria-label={t.settings.textSize}>
						{#each KOOT as k (k)}
							<button type="button" role="radio" class="chip" aria-checked={ilme.textSize === k} data-tekstikoko={k} disabled={prefsBusy}
								onclick={() => setPrefs({ appearance: { textSize: k } })}>{t.settings.textSizes[k]}</button>
						{/each}
					</div>
				</fieldset>
				<fieldset>
					<legend>{t.settings.density}</legend>
					<div class="chips" role="radiogroup" aria-label={t.settings.density}>
						{#each TIHEYDET as d (d)}
							<button type="button" role="radio" class="chip" aria-checked={ilme.density === d} data-tiheys-valinta={d} disabled={prefsBusy}
								onclick={() => setPrefs({ appearance: { density: d } })}>{t.settings.densities[d]}</button>
						{/each}
					</div>
				</fieldset>
			</section>
				<section aria-label={t.asetukset.etusivu}>
					<a class="rivi" href="/etusivu" data-etusivu-linkki><span><strong>{t.asetukset.etusivu}</strong><span class="arvo">{t.asetukset.etusivuKuvaus}</span></span><Icon name="chevronRight" /></a>
				</section>
			{/if}

			{#if osio === 'toisto' && profile}
				<SoitinAsetukset osa="profiili" otsikko={false} onnotice={(text) => (notice = text)} />
			{/if}

			{#if osio === 'ilmoitukset' && profile}
				<UutuusAsetukset onnotice={(text) => (notice = text)} />
			{/if}

			{#if osio === 'yksityisyys' && profile}
				<section aria-label={t.asetukset.osiot.yksityisyys}>
					<YksityisyysAsetukset onnotice={(text) => (notice = text)} />
				</section>
			{/if}

			{#if osio === 'laite'}
				{#if androidSovellus()}
				<!-- 0.23.0: puhelinsovelluksen omat asetukset (palvelin, lataukset, lukitus, päivitykset) ja ladatut. -->
				<section aria-labelledby="puhelinsovellus" data-puhelinsovellus>
					<h2 id="puhelinsovellus">{t.asetukset.puhelinsovellus}</h2>
					<p class="muted">{t.asetukset.puhelinsovellusKuvaus}</p>
					<div class="row">
						<button class="btn" type="button" onclick={() => androidille({ t: 'asetukset' })} data-sovelluksen-asetukset>{t.asetukset.puhelinsovellusAsetukset}</button>
						<button class="btn" type="button" onclick={() => androidille({ t: 'lataukset' })} data-sovelluksen-lataukset><Icon name="download" />{t.asetukset.puhelinsovellusLataukset}</button>
					</div>
				</section>
				{/if}
				{#if nayta('kieli')}
				<section aria-labelledby="kieli">
					<h2 id="kieli">{t.kieli.title}</h2>
					<KieliValinta />
					<p class="muted small">{t.kieli.hint}</p>
				</section>
				{/if}
				{#if nayta('toisto')}<SoitinAsetukset osa="laite" otsikko={false} onnotice={(text) => (notice = text)} />{/if}
				{#if nayta('sovellukset')}
				<!-- 0.33.1 (päätös 13.12.2026): yksi Sovellukset-kortti neljän sijaan. Kortin osat tulevat täältä, koska
				     tila (palvelimen oma paketti, selaimen asennuskehote) on tällä sivulla. -->
				{#snippet palvelimenApk()}
					<!-- J6: palvelimen oma APK (ylläpitäjä on asettanut sen jakeluun) Android-selaimessa. -->
					<div id="sovellus" data-mobiilisovellus>
						<p class="muted">{t.asetukset.sovellusKuvaus}</p>
						<div class="row">
							<a class="btn primary" href={sovellus!.osoite} download data-lataa-sovellus><Icon name="download" />{t.asetukset.sovellusLataa}</a>
							<span class="muted small">{sovellus!.versionName} · {megatavut(sovellus!.koko)}</span>
						</div>
						<p class="muted small">{t.asetukset.sovellusOhje}</p>
					</div>
				{/snippet}
				{#snippet selaimenAsennus()}
					<div class="alaosa" data-asenna>
						<p><strong>{t.asetukset.asenna}</strong></p>
						<p class="muted">{t.asetukset.asennaKuvaus}</p>
						{#if kehote}
							<div class="row"><button class="btn" type="button" onclick={asennaSovellukseksi} data-asenna-nappi><Icon name="download" />{t.asetukset.asennaNappi}</button></div>
						{:else}
							<p class="muted small" data-asenna-ohje>{safari ? t.asetukset.asennaSafari : t.asetukset.asennaChrome}</p>
						{/if}
					</div>
				{/snippet}
				{#snippet muutLaitteet()}
					{#if sovellus && !android}
						<p class="muted small" id="sovellus" data-mobiilisovellus><span data-sovellus-muu>{t.asetukset.sovellusMuu}</span></p>
					{/if}
					<!-- Deplex 0.3: ylläpitäjän asettamat sovelluslinkit (Palvelimen asetukset → Ominaisuudet). -->
					{#if session.features.tvApp || (session.features.mobileApp && !sovellus)}
						<ul class="applinks" data-sovellukset>
							{#if session.features.tvApp}<li><a href={session.features.tvApp} target="_blank" rel="noopener" data-tv-linkki>{ts.adm.appsTv}</a></li>{/if}
							{#if session.features.mobileApp && !sovellus}<li><a href={session.features.mobileApp} target="_blank" rel="noopener" data-mobiili-linkki>{ts.adm.appsMobile}</a></li>{/if}
						</ul>
					{/if}
				{/snippet}
				<SovellusLataus
					apk={sovellus && android ? palvelimenApk : undefined}
					selain={tietokone && !asennettu && me?.kind !== 'laite' && (kehote || safari || chromium) ? selaimenAsennus : undefined}
					muut={muutLaitteet}
				/>
				{/if}
			{/if}

			{#if osio === 'turvallisuus'}
				{#if nayta('tili') && isOwner && me?.kind !== 'laite'}
					<!-- Deplex: oma tili (paikallinen: salasana ja TOTP; OIDC: ilmoitus). -->
					<TiliAsetukset />
				{/if}
				{#if nayta('avaimet') && profile?.hasPin && me?.kind !== 'laite'}
					<section aria-label={t.avain.title} id="avaimet">
						<AvainAsetukset profileId={profile.id} onnotice={(text) => (notice = text)} />
					</section>
				{/if}
				{#if nayta('pin') && isOwner}
					<section aria-label={t.settings.changePin}>
						<h2>{t.picker.withPin}</h2>
						<div class="row"><button class="btn" type="button" onclick={async () => (await verifyOwner()) && (ownerPin = true)} data-vaihda-pin>{t.settings.changePin}</button></div>
					</section>
				{/if}
				{#if nayta('tili')}
				<section aria-labelledby="tili">
					<h2 id="tili">{t.settings.aboutTitle}</h2>
					{#if me}<p>{t.settings.signedInAs(me.account.name)}</p>{/if}
					<!-- beta.22 (päätös: rivi Asetuksiin): kaikki näkevät, mitä ylläpitäjä näkee katselusta. -->
					<p class="muted small" data-privacy>{t.settings.privacy}</p>
					<p class="muted small">{t.settings.about(session.version || '0.1.0')}</p>
				</section>
				<section class="vaara" aria-label={t.nav.logout}>
					<div class="row"><button class="btn danger" type="button" onclick={logout} data-kirjaudu-ulos>{t.nav.logout}</button></div>
				</section>
				{/if}
			{/if}

			{#if osio === 'perhe'}
				{#if nayta('profiilit') && isOwner}
				<section aria-labelledby="profiilit">
					<h2 id="profiilit">{t.settings.profiles}</h2>
					<ul class="profiles">
						{#each profiles as p (p.id)}
							<li>
								<Avatar name={p.name} color={p.avatarColor} image={p.avatar} size="2.6rem" />
								<p class="pname"><strong>{p.name}</strong><br /><span class="muted">{describe(p)}</span>
									{#if p.locked && p.pinLockedUntil}<br /><span class="locked">{t.picker.lockedUntil(timeOfDay(p.pinLockedUntil))}</span>{/if}
								</p>
								<button class="btn" type="button" onclick={() => openEditor(p)}>{t.settings.edit}</button>
							</li>
						{/each}
					</ul>
					<div class="row">
						<button class="btn" type="button" onclick={() => openEditor(null)}>{t.settings.addProfile}</button>
					</div>
				</section>
				{/if}
				<!-- 1.10: Kuvat (Immich): oma avain ja muiden profiilien albumit. -->
				{#if nayta('kuvat') && isOwner && session.photos}
					<KuvatAsetukset {guarded} onnotice={(x) => (notice = x)} />
				{/if}
				{#if nayta('laitteet') && manageDevices}
				<section aria-labelledby="laitteet">
					<h2 id="laitteet">{t.devices.title}</h2>
					<p class="muted">{t.devices.intro}</p>
					{#if devices === null}
						<p class="muted">{t.app.loading}</p>
					{:else if devices.length === 0}
						<p class="muted">{t.devices.none}</p>
					{:else}
						<ul class="devices">
							{#each devices as d (d.id)}
								<li data-laite={d.id}>
									<p class="pname">
										<strong>{d.name}</strong>
										{#if d.kioski}<span class="badge" data-kioski>{t.devices.kioskBadge}</span>{/if}
										{#if d.vieras}<span class="badge" data-vieras>{t.devices.guestBadge}</span>{/if}
										<br /><span class="muted">{t.devices.added(shortDate(d.createdAt))}, {t.devices.lastSeen(shortDate(d.lastSeenAt))}{#if d.tvVersio}, {t.devices.tvVersion(d.tvVersio)}{/if}</span>
										{#if d.kioski && d.kioskiProfiili}<br /><span class="muted small">{t.devices.kioskProfile(d.kioskiProfiili)}</span>{/if}
										{#if isOwner && !d.kioski && !d.vieras && !d.kioskiMahdollinen}<br /><span class="muted small">{t.devices.kioskNeedsUpdate}</span>{/if}
										{#each d.luvat ?? [] as l (l.accountId)}
											<br /><span class="muted small" data-lupa={l.accountId}
												>{t.devices.allowedAlways}: {l.name}
												<button class="btn quiet" type="button" disabled={devicesBusy} onclick={() => peruLupa(d, l.accountId)} data-peru-lupa
													>{t.devices.revokeAllowed}</button
												></span
											>
										{/each}
									</p>
									<span class="toiminnot">
										{#if isOwner && d.kioski}
											<button class="btn quiet" type="button" disabled={devicesBusy} onclick={() => kioski(d, false)} data-kioski-pois>{t.devices.kioskOff}</button>
										{:else if isOwner && d.kioskiMahdollinen}
											<button class="btn quiet" type="button" disabled={devicesBusy} onclick={() => kioski(d, true)} data-kioski-paalle>{t.devices.kioskOn}</button>
										{/if}
										<button class="btn quiet" type="button" disabled={devicesBusy} onclick={() => removeDevice(d)}>{t.devices.remove}</button>
									</span>
								</li>
							{/each}
						</ul>
						{#if devices.length > 1}
							<div class="row"><button class="btn danger" type="button" disabled={devicesBusy} onclick={() => removeDevice(null)}>{t.devices.removeAll}</button></div>
						{/if}
					{/if}
					<form class="liita" onsubmit={liitaKoodilla} data-liita-koodilla>
						<label for="liita-koodi">{t.devices.pairWithCode}</label>
						<span class="row">
							<input id="liita-koodi" class="input" autocomplete="off" autocapitalize="characters" spellcheck="false" maxlength="12" placeholder="ABCD-EFGH" bind:value={liitaKoodi} />
							<button class="btn" type="submit" disabled={!liitaKoodi.trim()}>{t.devices.find}</button>
						</span>
						<span class="muted small">{t.devices.pairWithCodeIntro}</span>
					</form>
					<!-- 0.33.1 (päätös 13.12.2026): kioskin selitys vasta, kun listassa on televisio, johon sen voi kytkeä. -->
					{#if isOwner && devices?.some((d) => d.kioski || d.kioskiMahdollinen)}<p class="muted small" data-kioski-selitys>{t.devices.kioskIntro}</p>{/if}
				</section>
				{/if}
				{#if nayta('laitteet') && paaYllapito}
					<LiitetytLaitteet versio={laitteetVersio} onmuutos={loadDevices} />
				{/if}
				{#if nayta('kutsut') && yllapitoAuki}
					<!-- Deplex: kutsut paikallisille tileille ja tilien lista (ylläpitäjän pääprofiili). -->
					<KutsutAdmin />
				{/if}
			{/if}

			{#if yksiOsa(osio)}
			{#if kohta && (JA_KOHDAT as string[]).includes(kohta)}<JarjestelmaAdmin {kohta} />{/if}
			{#if kohta === 'linkkikortit'}<LinkkikortitAdmin />{/if}
			{#if kohta === 'ulkoasut'}<UlkoasutAdmin />{/if}
			{#if kohta === 'tekoaly'}<TekoalyAdmin /><KielimalliAdmin />{/if}
			{#if kohta === 'avustaja'}<AvustajaAdmin />{/if}
			{#if kohta === 'palvelin'}
			<section aria-labelledby="palvelin">
				<h2 id="palvelin">{t.settings.server}</h2>
				{#if status}
					<dl class="facts">
						<div>
							<dt>{t.settings.engine}</dt>
							<dd>
								{#if status.engine.ready}Jellyfin {status.engine.version ?? ''}{:else}{status.engine.error ?? t.app.engineStarting}{/if}
							</dd>
						</div>
						{#if status.counts}
							<div>
								<dt>{t.settings.content}</dt>
								<dd>
									{t.settings.counts(status.counts.movies, status.counts.series, status.counts.episodes)}
									{#if status.counts.albums}<br />{t.settings.musicCounts(status.counts.albums, status.counts.songs ?? 0)}{/if}
								</dd>
							</div>
						{/if}
						{#if status.hwaccel}
							<div><dt>{t.settings.hwaccel}</dt><dd>{status.hwaccel === 'none' ? '–' : status.hwaccel.toUpperCase()}</dd></div>
						{/if}
						{#if status.scan}
							<div>
								<dt>{t.settings.lastScan}</dt>
								<dd>
									{#if status.scan.state === 'Running'}
										{t.settings.scanRunning(status.scan.progress ?? 0)}
									{:else if status.scan.lastResult}
										{new Date(status.scan.lastResult.endTime).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' })}, {t.settings.scanResult(status.scan.lastResult.status)}
									{:else}
										–
									{/if}
								</dd>
							</div>
						{/if}
					</dl>
					{#if status.libraries.length}
						<ul class="libs">
							{#each status.libraries as lib (lib.id)}
								<li>
									<span>{lib.name}</span><span class="muted">{t.settings.folders(lib.paths ?? 0)}</span>
									<!-- 0.20.1: kappaleet, joita moottori ei pystynyt lukemaan (yleensä tiedosto-oikeudet). -->
									{#if lib.unreadable}
										<span class="lukematta" role="note" data-lukemattomat={lib.unreadable}><Icon name="bug" />{ts.lukemattomat(lib.unreadable)}</span>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
					<button class="btn" type="button" onclick={scan} disabled={scanBusy || !status.engine.ready || status.scan?.state === 'Running'}>
						{t.settings.scan}
					</button>
				{:else}
					<p class="muted">{t.app.loading}</p>
				{/if}
			</section>
			{/if}
			{#if kohta === 'loki'}<LokiAdmin />{/if}
			{#if kohta === 'varmuuskopio'}<VarmuuskopioAdmin />{/if}
			{#if kohta === 'paivitykset'}<PaivityksetAdmin />{/if}
			{#if kohta === 'jftehtavat'}<JellyfinTehtavat />{/if}
			{#if kohta === 'liitannaiset'}<LiitannaisetAdmin />{/if}
			{#if kohta === 'suoratv'}<SuoraTvAdmin onnotice={(text) => (notice = text)} />{/if}
			{#if kohta === 'matka'}<MatkaAdmin onnotice={(text) => (notice = text)} />{/if}
			{/if}

			{#if osio === 'kirjastot'}
				<KirjastotAdmin onnotice={(text) => (notice = text)} />
			{/if}

			{#if osio === 'tehtavat'}
				{#if nayta('vikailmoitukset')}<BugReportsAdmin onnotice={(text) => (notice = text)} />{/if}
				{#if nayta('toiveet') && session.wishes}
					<WishesAdmin onnotice={(text) => (notice = text)} />
				{/if}
				{#if nayta('kappaletoiveet') && session.songWishes}<SongWishesAdmin onnotice={(text) => (notice = text)} />{/if}
				{#if nayta('radiolahteet') && session.radio}<RadioSourcesAdmin onnotice={(text) => (notice = text)} />{/if}
			{/if}

			{#if osio === 'sisalto'}
				{#if nayta('alkuteemat')}<AlkuteemaAdmin onnotice={(text) => (notice = text)} />{/if}
				{#if nayta('kanavalahteet')}<KanavalahteetAdmin onnotice={(text) => (notice = text)} />{/if}
			{/if}

			{#if osio === 'laitteet'}
				{#if nayta('tv')}<TvAdmin onnotice={(text) => (notice = text)} />{/if}
				{#if nayta('mobiili')}<TvAdmin laji="mobiili" onnotice={(text) => (notice = text)} />{/if}
			{/if}

			{#if osio === 'tilastot'}
				<StatsAdmin />
			{/if}

			{#if osio === 'live'}
				<LiveAdmin />
			{/if}
		{/if}
	</div>
</div>

<p class="toast" class:shown={!!notice} role="status" aria-live="polite">{notice}</p>

{#if editing}
	<ProfileEditor
		profile={editing.profile}
		libraries={catalog.libraries}
		save={saveProfile(editing.profile)}
		setAvatar={editing.profile ? avatarFor(editing.profile) : undefined}
		remove={editing.profile ? removeProfile(editing.profile) : undefined}
		clearPin={editing.profile ? clearProfilePin(editing.profile) : undefined}
		vartioitu={guarded}
		onnotice={(text) => (notice = text)}
		setPin={() => (pinFor = editing?.profile ?? null)}
		onclose={() => (editing = null)}
	/>
{/if}

{#if pinFor}
	<NewPinDialog title={t.pin.enterFor(pinFor.name)} onsubmit={setProfilePin} onclose={() => (pinFor = null)} />
{/if}

{#if ownerPin}
	<NewPinDialog title={t.settings.changePin} onsubmit={changeOwnerPin} onclose={() => (ownerPin = false)} />
{/if}

{#if pinPrompt}
	<PinDialog message={t.pin.verifyOwner} ondone={() => finishPrompt(true)} oncancel={() => finishPrompt(false)} />
{/if}

<style>
	/* beta.59 (vaihtoehto C): sivupalkki + sisältö tietokoneella, yleiskuva → osio puhelimessa. */
	.asetukset {
		padding-top: 6.4rem;
		display: grid;
		grid-template-columns: 15rem minmax(0, 48rem);
		gap: 3.2rem;
		align-items: start;
	}

	.sivupalkki {
		position: sticky;
		top: 6.4rem;
		display: grid;
		gap: 1rem;
	}

	.sivupalkki .otsikko {
		font-size: var(--fs-xl);
		color: var(--snow);
		text-decoration: none;
	}

	.sivupalkki nav {
		display: grid;
		gap: 0.15rem;
	}

	.sivupalkki nav a,
	.sivupalkki .toinen {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		padding: 0.55rem 0.75rem;
		border-radius: 10px;
		color: var(--frost);
		text-decoration: none;
	}

	.sivupalkki nav a:hover,
	.sivupalkki .toinen:hover {
		background: var(--night-2);
		color: var(--snow);
	}

	.sivupalkki nav a[aria-current='page'] {
		background: var(--night-2);
		color: var(--snow);
		box-shadow: inset 3px 0 0 var(--sun);
	}

	.sivupalkki .toinen {
		border-top: 1px solid var(--line);
		border-radius: 0;
		padding-top: 1rem;
	}

	.merkki {
		margin-left: auto;
		min-width: 1.4rem;
		padding: 0 0.4rem;
		border-radius: 999px;
		background: var(--sun);
		color: var(--sun-ink);
		font-size: var(--fs-s);
		text-align: center;
	}

	/* 0.19.0: Tilan alivalikko (sisennetty) ja puhelimen osarivi. */
	.alivalikko {
		display: grid;
		gap: 0.1rem;
		margin: 0.15rem 0 0.4rem 2.1rem;
		padding-left: 0.6rem;
		border-left: 1px solid var(--border, rgba(127, 127, 127, 0.3));
	}
	.alivalikko a {
		padding: 0.3rem 0.6rem;
		font-size: 0.92rem;
		border-radius: 8px;
		opacity: 0.8;
	}
	.alivalikko a[aria-current='page'] {
		opacity: 1;
		font-weight: 600;
		background: color-mix(in srgb, currentColor 8%, transparent);
	}
	.kohdat-rivi {
		display: none;
	}
	@media (max-width: 52rem) {
		.kohdat-rivi {
			display: flex;
			gap: 0.4rem;
			overflow-x: auto;
			padding-bottom: 0.4rem;
			margin-bottom: 0.6rem;
		}
		.kohdat-rivi a {
			flex: none;
			padding: 0.35rem 0.75rem;
			border-radius: 999px;
			border: 1px solid var(--border, rgba(127, 127, 127, 0.3));
			font-size: 0.9rem;
			white-space: nowrap;
		}
		.kohdat-rivi a[aria-current='page'] {
			background: color-mix(in srgb, currentColor 12%, transparent);
			font-weight: 600;
		}
	}
	:global(.hakukorostus) {
		outline: 2px solid var(--accent, #d4a94a);
		outline-offset: 4px;
		border-radius: 4px;
		transition: outline-color 0.4s;
	}
	.haku {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.45rem 0.75rem;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--night-1);
		color: var(--frost);
	}

	.haku input {
		flex: 1;
		min-width: 0;
		border: 0;
		background: transparent;
		color: var(--snow);
		font: inherit;
		outline: none;
	}

	.haku:focus-within {
		border-color: var(--sun);
	}

	.haku-ylakulma {
		display: none;
	}

	.sisalto {
		display: grid;
		gap: 1.6rem;
		min-width: 0;
	}

	.sisalto > h1,
	.osio-otsikko h1 {
		font-size: var(--fs-2xl);
		display: flex;
		align-items: center;
		gap: 0.6rem;
	}

	.laajuus {
		color: var(--frost);
		font-size: var(--fs-s);
		margin-top: 0.3rem;
	}

	.takaisin {
		display: none;
		align-items: center;
		gap: 0.3rem;
		color: var(--frost);
		text-decoration: none;
		font-size: var(--fs-s);
	}

	/* Yleiskuva ja hakutulokset: rivi = kuvake, nimi + nykyinen arvo, nuoli. */
	.lista {
		list-style: none;
		margin: 0;
		padding: 0;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
		overflow: hidden;
	}

	.lista li + li {
		border-top: 1px solid var(--line);
	}

	.lista a,
	.rivi {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: 0.9rem;
		padding: 0.95rem 1.1rem;
		color: var(--snow);
		text-decoration: none;
	}

	.rivi {
		grid-template-columns: 1fr auto;
		padding: 0;
	}

	.lista a:hover {
		background: var(--night-2);
	}

	.lista a > span,
	.rivi > span {
		display: grid;
		gap: 0.15rem;
	}

	.arvo {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.tyhja {
		padding: 0.95rem 1.1rem;
	}

	/* Osion sisältö korteiksi: myös alikomponenttien omat osiot (:global), jotta ilme on yhtenäinen. */
	.sisalto :global(section) {
		display: grid;
		gap: 1.1rem;
		padding: 1.3rem 1.4rem;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
	}

	.sisalto :global(section section) {
		padding: 0;
		border: 0;
		background: none;
	}

	.sisalto :global(section h2) {
		font-size: var(--fs-l);
	}

	.sisalto :global(fieldset) {
		border: 0;
		margin: 0;
		padding: 0;
		min-width: 0;
	}

	.sisalto :global(legend) {
		color: var(--frost);
		font-size: var(--fs-s);
		margin-bottom: 0.6rem;
		padding: 0;
	}

	.vaara {
		border-color: color-mix(in srgb, var(--lingon) 45%, var(--line)) !important;
	}

	@media (max-width: 52rem) {
		.asetukset {
			grid-template-columns: minmax(0, 1fr);
			gap: 1.6rem;
		}

		.sivupalkki {
			display: none;
		}

		.haku-ylakulma {
			display: block;
		}

		.takaisin {
			display: inline-flex;
		}

		.sisalto :global(section) {
			padding: 1.1rem;
		}
	}

	.devices {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.8rem;
	}

	.badge {
		display: inline-block;
		margin-left: 0.4rem;
		padding: 0 0.45rem;
		border: 1px solid var(--line);
		border-radius: 0.6rem;
		color: var(--snow);
		font-size: var(--fs-s);
	}

	.toiminnot {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		justify-content: flex-end;
	}

	.liita {
		display: grid;
		gap: 0.35rem;
		margin-top: 0.8rem;
	}

	.liita input {
		min-width: 0;
		max-width: 12rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
	}

	.devices li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.9rem;
	}

	.who,
	.profiles li {
		display: flex;
		align-items: center;
		gap: 0.9rem;
	}

	.themes {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
	}

	.theme {
		display: grid;
		justify-items: center;
		gap: 0.45rem;
		min-width: 6.4rem;
		padding: 0.7rem 0.8rem 0.6rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: transparent;
		cursor: pointer;
		color: var(--frost);
	}

	.theme[aria-checked='true'] {
		border-color: var(--sun);
		color: var(--snow);
		box-shadow: 0 0 0 1px var(--sun);
	}

	/* Teeman näyte: yötaivas ja horisonttiviiva sen omissa väreissä. */
	.sample {
		position: relative;
		width: 4.6rem;
		height: 2.8rem;
		border-radius: 6px;
		overflow: hidden;
		box-shadow: inset 0 0 0 1px rgb(127 127 127 / 0.3);
	}

	.sample .line {
		position: absolute;
		left: 10%;
		right: 10%;
		top: 64%;
		height: 2px;
		border-radius: 1px;
	}

	[data-preview='yo'] .sample {
		background: linear-gradient(180deg, #070c16, #16233b);
	}
	[data-preview='yo'] .line {
		background: #e0bc68;
	}
	[data-preview='kaamos'] .sample {
		background: linear-gradient(180deg, #0b0814, #2b2349);
	}
	[data-preview='kaamos'] .line {
		background: #f2a7c3;
	}
	[data-preview='ruska'] .sample {
		background: linear-gradient(180deg, #0f0c0a, #342821);
	}
	[data-preview='ruska'] .line {
		background: #f08a4b;
	}
	[data-preview='valo'] .sample {
		background: linear-gradient(180deg, #ffffff, #e3e9f0);
	}
	[data-preview='valo'] .line {
		background: #8a5b0a;
	}
	/* beta.47: kuvateema — pienoismaisema ja teeman korostus lyhyenä viivana taivaalla. */
	.kuva .sample {
		background:
			var(--esik-maisema) center bottom / 100% auto no-repeat,
			var(--esik-taivas);
	}
	.kuva .line {
		top: 22%;
		right: auto;
		width: 34%;
		background: var(--esik-korostus);
	}
	.ryhma {
		margin: 1.1rem 0 0.6rem;
		color: var(--mist);
		font-size: var(--fs-s);
	}
	/* beta.45: Oma — puoliksi tumma ja vaalea pohja, viiva valitulla korostuksella. */
	[data-preview='oma'] .sample {
		background: linear-gradient(115deg, #070c16 0 50%, #eef2f6 50% 100%);
	}
	[data-preview='oma'] .line {
		background: var(--oma, #e0bc68);
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.chip {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.45rem 0.95rem;
		background: transparent;
		color: inherit;
		cursor: pointer;
		font: inherit;
	}
	.chip[aria-checked='true'] {
		background: var(--sun);
		border-color: var(--sun);
		color: var(--sun-ink);
	}
	.chip:disabled {
		opacity: 0.5;
		cursor: default;
	}

	.accents {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		align-items: center;
	}
	.accent {
		position: relative;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 50%;
		border: 2px solid var(--night-0);
		background: var(--c);
		box-shadow: 0 0 0 1px var(--line);
		cursor: pointer;
		padding: 0;
	}
	.accent[aria-checked='true'],
	.accent.checked {
		box-shadow: 0 0 0 2px var(--snow);
	}
	.accent:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.accent.custom {
		display: grid;
		place-items: center;
		background: conic-gradient(#e05565, #f08a4b, #e0bc68, #3fc7a0, #5bb8e0, #2c6fb5, #b07cd8, #e05565);
		color: #fff;
		font-weight: 700;
		text-shadow: 0 1px 2px rgb(0 0 0 / 0.6);
	}
	.accent.custom.checked {
		background: var(--c);
	}
	.accent.custom input {
		position: absolute;
		inset: 0;
		opacity: 0;
		width: 100%;
		height: 100%;
		cursor: pointer;
		border: 0;
		padding: 0;
	}
	.accent.custom:focus-within {
		outline: var(--focus);
		outline-offset: 3px;
	}

	.profiles {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.9rem;
	}

	.pname {
		flex: 1;
		min-width: 0;
	}

	.locked {
		color: var(--lingon);
		font-size: var(--fs-s);
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.7rem;
	}

	.facts {
		margin: 0;
		display: grid;
		gap: 0.7rem;
	}

	.facts div {
		display: flex;
		flex-wrap: wrap;
		gap: 0.2rem 1rem;
	}

	dt {
		color: var(--frost);
		min-width: 12rem;
	}

	dd {
		margin: 0;
	}

	.libs {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
	}

	.libs li {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 1rem;
		max-width: 30rem;
		padding-bottom: 0.4rem;
		border-bottom: 1px solid var(--line);
	}

	.libs .lukematta {
		flex-basis: 100%;
		display: flex;
		gap: 0.5rem;
		align-items: flex-start;
		font-size: var(--fs-s);
		color: var(--snow);
		padding: 0.45rem 0.6rem;
		border-radius: 6px;
		background: color-mix(in oklab, var(--sun, #d9a441) 16%, transparent);
	}

	.small {
		font-size: var(--fs-s);
	}

	.toast {
		position: fixed;
		left: 50%;
		bottom: 2rem;
		z-index: 30;
		transform: translate(-50%, 1rem);
		padding: 0.75rem 1.2rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		border-left: 3px solid var(--sun);
		background: var(--night-2);
		color: var(--snow);
		box-shadow: var(--shadow);
		opacity: 0;
		pointer-events: none;
		transition:
			opacity 0.2s var(--ease),
			transform 0.2s var(--ease);
	}

	.toast.shown {
		opacity: 1;
		transform: translate(-50%, 0);
	}
	/* 0.33.1: Sovellukset-kortin alaosa (selaimen asennus). */
	.alaosa {
		margin-top: 1rem;
	}

	/* 0.37.0: ulkoasun valinta pienoisnäytteillä. */
	.ulkoasut {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(9.5rem, 100%), 1fr));
		gap: 0.8rem;
	}

	.ulkoasu {
		display: grid;
		gap: 0.35rem;
		align-content: start;
		text-align: left;
		padding: 0.7rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		cursor: pointer;
		font: inherit;
	}

	.ulkoasu[aria-checked='true'] {
		border-color: var(--sun);
		box-shadow: 0 0 0 1px var(--sun);
		color: var(--snow);
	}

	.u-nimi {
		font-weight: 650;
		color: var(--snow);
	}

	.u-kuvaus {
		font-size: var(--fs-xs);
		line-height: 1.35;
	}

	.u-nayte {
		display: grid;
		grid-template-columns: 1fr;
		grid-template-rows: 1fr 4fr 2.6fr;
		gap: 0.25rem;
		aspect-ratio: 16 / 9;
		padding: 0.35rem;
		border-radius: 6px;
		background: var(--u-tausta);
		overflow: hidden;
	}

	.u-nayte.sivu {
		grid-template-columns: 1.3rem 1fr;
		grid-template-rows: 4fr 2.6fr;
	}

	.u-palkki {
		border-radius: 2px;
		background: color-mix(in oklab, var(--u-teksti) 22%, transparent);
	}

	.u-nayte.sivu .u-palkki {
		grid-row: 1 / 3;
	}

	.u-nosto {
		display: flex;
		align-items: flex-end;
		padding: 0.2rem;
		background: linear-gradient(110deg, color-mix(in oklab, var(--u-pinta) 90%, black), color-mix(in oklab, var(--u-korostus) 30%, var(--u-pinta)));
	}

	.u-nayte.kehys .u-nosto {
		border-radius: 3px;
	}

	.u-nappi {
		width: 1.3rem;
		height: 0.4rem;
		border-radius: 2px;
		background: var(--u-korostus);
	}

	.u-kortit {
		display: grid;
		grid-template-columns: repeat(6, 1fr);
		gap: 0.15rem;
	}

	.u-nayte.vaaka .u-kortit {
		grid-template-columns: repeat(4, 1fr);
	}

	.u-kortit span {
		border-radius: 2px;
		background: color-mix(in oklab, var(--u-teksti) 30%, var(--u-pinta));
	}
</style>
