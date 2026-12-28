<script lang="ts">
	import { takaisin } from '$lib/nav';
	import { androidille, palaaSivulta } from '$lib/android';
	import { KATKOKANAVA } from '$lib/katko';
	import { onMount, tick, untrack } from 'svelte';
	import type HlsType from 'hls.js';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError, get, post, put, sized } from '$lib/api';
	import { bugReport } from '$lib/bugreport.svelte';
	import { detectCaps, merkitseToimimaton, toistoCaps, type Caps } from '$lib/caps';
	import type { PlaybackStartBody } from '$lib/gen/PlaybackStartBody';
	import { absoluuttinen, asetaSoitin, kaytettavaSoitin, lopetaMpv, lopetaUpotus, mediaSeuraava, mpvTila, naytonEsto, toistaMpv, toistaUpotettu, upotusOhjaa, upotusTila, type Soitin, type UpotusTila } from '$lib/tyopoyta';
	import UpotettuSoitin from '$lib/components/UpotettuSoitin.svelte';
	import { note, playbackQuality, StallMeter } from '$lib/diagnostics';
	import { clock, episodeCode, language, TICKS } from '$lib/format';
	import { dateLocale, t } from '$lib/i18n';
	import { music } from '$lib/music.svelte';
	import { getQuality, QUALITIES, setQuality, type Quality } from '$lib/quality';
	import { soitin } from '$lib/soitin.svelte';
	import { kiinnitaTekstitys } from '$lib/tekstityksenKorkeus';
	import { luoAssPiirto, type AssPiirto } from '$lib/assPiirto';
	import { isResumable, pickEpisode } from '$lib/nextup';
	import { session } from '$lib/session.svelte';
	import { moveFocus } from '$lib/spatial';
	import { loadTekstitysTila, openTekstitys, tekstitys, type Muutos, type TekstitysTila } from '$lib/tekstitys.svelte';
	import type { Arvo, Esikatselu, Item, ItemDetail, Kohtaukset, Kohtaus, PlaybackStart, SubtitleTrack, Track, AudioTrack } from '$lib/types';
	import Arviointi from '$lib/components/Arviointi.svelte';
	import AikajanaKurkistus from '$lib/components/AikajanaKurkistus.svelte';
	import KohtausKuva from '$lib/components/KohtausKuva.svelte';
	import CastButton from '$lib/components/CastButton.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Toistotapa from '$lib/components/Toistotapa.svelte';

	type Dir = 'ArrowUp' | 'ArrowDown' | 'ArrowLeft' | 'ArrowRight';
	/** `valittu`: profiili valitsi ääniraidan itse (0.41.0: muistetaan sarjalle tai elokuvalle). */
	type Selection = { audioIndex?: number | null; subtitleIndex?: number | null; valittu?: boolean };

	const id = $derived(page.params.id ?? '');
	const fromStart = $derived(page.url.searchParams.get('alusta') === '1');
	/** beta.17: montako jaksoa on peräkkäin alkanut itsestään (laskuri loppui ilman painallusta). */
	const chain = $derived(Number.parseInt(page.url.searchParams.get('jatko') ?? '0', 10) || 0);
	/** 0.26.0: kohdesivun ääni- ja tekstitysvalinta (?aani=<raita>&teksti=<raita|-1>); puuttuva = oletus. */
	function alkuValinta(): Selection {
		const sel: Selection = {};
		const a = page.url.searchParams.get('aani');
		const x = page.url.searchParams.get('teksti');
		if (a !== null && /^\d{1,3}$/.test(a)) {
			sel.audioIndex = Number(a);
			sel.valittu = true;
		}
		if (x !== null && /^(-1|\d{1,3})$/.test(x)) sel.subtitleIndex = Number(x);
		return sel;
	}
	/** Jakso loppui: laskuri seuraavaan jaksoon (päätös 29.10.2026, vikailmoitus 209e8bff). beta.33:
	 *  pituus ja automaattisuus profiilin soitinasetuksista (oletus 15 s, päällä). */
	/** Kolmen itsestään alkaneen jakson jälkeen kysytään "Katsotko vielä?" (päätös 31.10.2026). */
	const STILL_WATCHING_AFTER = 3;

	let shell = $state<HTMLDivElement>();
	let video = $state<HTMLVideoElement>();
	let controlsEl = $state<HTMLDivElement>();
	let menuEl = $state<HTMLDivElement>();
	let playButton = $state<HTMLButtonElement>();

	let item = $state<ItemDetail | null>(null);
	let pb = $state<PlaybackStart | null>(null);
	// 0.34.0: 'upotettu' = mpv tässä ikkunassa (työpöytäsovellus, Linux), 'valinta' = soittimen valinta ensimmäisellä toistolla.
	let phase = $state<'loading' | 'ready' | 'error' | 'mpv' | 'upotettu' | 'valinta'>('loading');
	let upotus = $state<UpotusTila | null>(null);
	let upotettu = $state<UpotettuSoitin | null>(null);
	// 0.34.2: raitojen nimet samassa muodossa kuin tällä sivulla (mpv:n oma nimi on usein vain "Surround 5.1").
	let upotusAaniNimet = $state<string[]>([]);
	let upotusTekstiNimet = $state<string[]>([]);
	let odottaaValintaa: { sel: Selection; at: number; gen: number } | null = null;
	// 0.22.0: työpöytäsovelluksen mpv-toisto (lib/tyopoyta.ts): kohta ja tauko luetaan mpv:ltä.
	let mpvAjastin: ReturnType<typeof setInterval> | null = null;
	let mpvAika = 0;
	let mpvTauko = false;
	let mpvRaportoitu = 0;
	let failure = $state('');
	let paused = $state(true);
	let waiting = $state(true);
	let time = $state(0);
	let duration = $state(0);
	let bufferedEnd = $state(0);
	let volume = $state(1);
	let muted = $state(false);
	let fullscreen = $state(false);
	let visible = $state(true);
	let menu = $state<null | 'subs' | 'audio' | 'quality' | 'kohtaukset'>(null);
	/** beta.14: laatuvalinta tälle laitteelle (automaattinen = ydin päättää sijainnin mukaan).
	 *  beta.33: oletus erikseen kotona ja kodin ulkopuolella; tämä on vain soittimessa valittu. */
	let quality = $state<Quality | null>(null);
	let audioIndex = $state<number | null>(null);
	let subIndex = $state(-1);
	let burned = $state<number | null>(null);
	let scrub = $state<number | null>(null);
	/** beta.69: kohta, johon aikajanan nosto jo kelasi; perässä tuleva change-tapahtuma ei kelaa uudelleen. */
	let kelattuNostolla: number | null = null;
	let next = $state<Item | null>(null);
	/** 0.41.0: edellinen jakso (Edellinen jakso -painike). */
	let previous = $state<Item | null>(null);
	let nextDismissed = $state(false);
	let ending = $state<null | 'countdown' | 'ask' | 'manual'>(null);
	let countdown = $state(soitin.countdown);
	let countdownTimer: ReturnType<typeof setInterval> | undefined;
	let continueButton = $state<HTMLButtonElement>();
	let menuButton = $state<HTMLButtonElement>();

	let hls: HlsType | null = null;
	let hideTimer: ReturnType<typeof setTimeout> | undefined;
	let pendingSeek = 0;
	let reportedStart = false;
	/** Puskurointikatkot tämän kohteen toistossa (vikailmoitukseen, beta.13). */
	let stalls = new StallMeter();
	let reportedStop = false;
	let triedFallback = false;
	let generation = 0;
	let wakeLock: WakeLockSentinel | null = null;
	let pointerType = '';
	let hiddenAtPointer = false;
	/** beta.38: selaimen etätoisto (Remote Playback API). `remoteOn` = selain tukee rajapintaa;
	 *  `remoteState` seuraa yhteyttä. Yhdistettynä selain lähettää videon osoitteen laitteelle,
	 *  joka hakee sen itse, ja tämä sivu toimii kaukosäätimenä (tauko, kelaus, tekstitys). */
	let remoteOn = $state(false);
	let remoteState = $state<'disconnected' | 'connecting' | 'connected'>('disconnected');
	let remoteDetach: (() => void) | null = null;
	/** beta.46: segmentit (mainoskatkot tallenteissa, alkutunnukset, lopputekstit) ja ohitus profiilin asetuksen mukaan. */
	type Segmentti = { kind: 'mainos' | 'alkutunnus' | 'lopputekstit' | 'kertaus'; start: number; end: number };
	let segmentit = $state<Segmentti[]>([]);
	let ohitetut = new Set<number>();
	let peruttava = $state<{ paluu: number; kind: Segmentti['kind'] } | null>(null);
	let peruttavaTimer: ReturnType<typeof setTimeout> | undefined;
	/** beta.48: alkuteema (Media-tunnus tai oma video) ja ylläpitäjän tiedotekortti ennen kohdetta. Pääkohde
	 *  latautuu taustalla; se käynnistyy, kun alkuteema loppuu tai ohitetaan. */
	type AlkuVideo = { id: string; nimi: string; url: string; kesto: number };
	type AlkuKortti = { id: string; otsikko: string; teksti: string; kesto: number };
	type Alkuteema = { video: AlkuVideo | null; kortti: AlkuKortti | null };
	let alku = $state<{ vaihe: 'video' | 'kortti'; data: Alkuteema } | null>(null);
	let alkuVideo = $state<HTMLVideoElement>();
	let alkuOhita = $state<HTMLButtonElement>();
	let alkuKorttiTimer: ReturnType<typeof setTimeout> | undefined;
	/** Pääkohteen metatiedot latautuivat alkuteeman aikana: toisto alkaa vasta sen jälkeen. */
	let paaOdottaa = false;
	/** beta.49 (P-TRICKPLAY A): aikajanan esikatselukuvat toistettavalle versiolle (Jellyfin tekee ne öisin; null =
	 *  pelkkä aika). `kurkistus` = näytettävä kohta: hiiri aikajanan päällä, sormen veto tai kelaus näppäimillä. */
	let esikatselu = $state<Esikatselu | null>(null);
	let esikatseluLahde = '';
	/** 1.5: kohtaukset toistettavalle versiolle (luvut tai viiden minuutin välein; tyhjä = ei nappia). */
	let kohtaukset = $state<Kohtaukset | null>(null);
	let kohtauksetLahde = '';
	const nykyinenKohtaus = $derived.by(() => {
		const l = kohtaukset?.kohtaukset ?? [];
		let i = -1;
		for (let j = 0; j < l.length && l[j].alku <= time + 0.5; j++) i = j;
		return i;
	});
	let kurkistus = $state<{ aika: number; osuus: number } | null>(null);
	let kurkistusTimer: ReturnType<typeof setTimeout> | undefined;
	let aikajanaLeveys = $state(0);

	const title = $derived(item ? (item.type === 'episode' ? (item.seriesName ?? item.name) : item.name) : '');
	const subtitleLine = $derived(
		item?.type === 'episode' ? [episodeCode(item.seasonNumber, item.indexNumber), item.name].filter(Boolean).join(' ') : ''
	);
	const textSubs = $derived((pb?.subtitles ?? []).filter((s): s is SubtitleTrack & { url: string } => s.kind === 'text' && !!s.url));
	const shownTime = $derived(scrub ?? time);
	const remainingSec = $derived(duration > 0 ? Math.max(0, duration - time) : Infinity);
	const showNext = $derived(!!next && !nextDismissed && !ending && phase === 'ready' && duration > 120 && remainingSec <= 30);
	const chromeVisible = $derived(visible || paused || phase !== 'ready' || menu !== null);
	const nykyinenSegmentti = $derived(phase === 'ready' ? (segmentit.find((s) => time >= s.start && time < s.end - 1) ?? null) : null);
	const ohitustapa = (s: Segmentti) => (s.kind === 'mainos' ? soitin.skipAds : soitin.skipIntros);
	/** Ohita-painike: mainoskatkon ajan; alkutunnuksissa 8 ensimmäistä sekuntia tai kun ohjaimet ovat näkyvissä. */
	const ohitaNappi = $derived(
		nykyinenSegmentti && ohitustapa(nykyinenSegmentti) === 'ask' && remoteState === 'disconnected' && !ending &&
			(nykyinenSegmentti.kind === 'mainos' || time - nykyinenSegmentti.start < 8 || chromeVisible)
			? nykyinenSegmentti
			: null
	);

	// ------------------------------------------------------------------ käynnistys

	function minimalCaps(c: Caps): Caps {
		return { hevc: false, av1: false, vp9: false, mkv: false, webm: false, ac3: false, eac3: false, opus: false, flac: false, hlsNative: c.hlsNative, hdr: false, dovi5: false, dovi8: false, natiivi: false, kuvatekstit: false, aaniraidat: false };
	}

	async function begin(itemId: string): Promise<void> {
		const gen = ++generation;
		// Musiikki jää tauolle; jono säilyy, ja pienoissoitin palaa videon jälkeen.
		music.pause();
		teardown();
		phase = 'loading';
		failure = '';
		next = null;
		previous = null;
		suljeArvio();
		nextDismissed = false;
		triedFallback = false;
		time = 0;
		stalls = new StallMeter();
		mykistysTarkistettu = false;
		mykistysVihje = null;
		duration = 0;
		segmentit = [];
		ohitetut = new Set();
		peruttava = null;
		esikatselu = null;
		esikatseluLahde = '';
		kohtaukset = null;
		kohtauksetLahde = '';
		tekstiSiirto = lueSiirto(itemId);
		lopetaKurkistus();
		try {
			const detail = await get<ItemDetail>(`/api/items/${itemId}`);
			if (gen !== generation) return;
			if (detail.type === 'series' || detail.type === 'season') {
				// Sarjan tai kauden "Katso": seuraava katsottava jakso.
				const seriesId = detail.type === 'series' ? detail.id : detail.seriesId;
				const q = detail.type === 'season' ? `?seasonId=${detail.id}` : '';
				const eps = await get<{ items: Item[] }>(`/api/shows/${seriesId}/episodes${q}`);
				const ep = pickEpisode(eps.items);
				if (gen !== generation) return;
				if (!ep) throw new Error('ei jaksoja');
				goto(`/katso/${ep.id}`, { replaceState: true });
				return;
			}
			item = detail;
			setMediaSession(detail);
			// beta.46: segmentit taustalla; puuttuminen tai virhe ei estä toistoa.
			get<{ segments: Segmentti[] }>(`/api/items/${detail.id}/segmentit`)
				.then((r) => {
					if (gen === generation) segmentit = r.segments ?? [];
				})
				.catch(() => {});
			const progress = detail.userData?.progress ?? 0;
			const at = !fromStart && isResumable(detail) && progress < 0.95 ? (detail.userData?.positionTicks ?? 0) / TICKS : 0;
			// 0.23.0: puhelinsovelluksessa video avautuu sovelluksen omaan soittimeen.
			const valinta = alkuValinta();
			if (androidille({ t: 'toista', id: detail.id, alku: at, aani: valinta.audioIndex ?? undefined, teksti: valinta.subtitleIndex ?? undefined })) {
				palaaSivulta(`/kohde/${detail.id}`);
				return;
			}
			// beta.48 (P-TOISTO A): alkuteema vain alusta alkavalle elokuvalle tai jaksolle, ei jatkettaessa eikä
			// itsestään alkaneen seuraavan jakson eteen. Ydin päättää muun (asetukset, katselukerta, kohderyhmä).
			if (at === 0 && chain === 0 && (detail.type === 'movie' || detail.type === 'episode')) {
				const a = await haeAlkuteema(detail);
				if (gen !== generation) return;
				if (a && (a.video || a.kortti)) aloitaAlku(a);
			}
			await start(valinta, at, gen);
			if (detail.type === 'episode') {
				get<{ next: Item | null; previous?: Item | null }>(`/api/items/${detail.id}/next`)
					.then((r) => {
						if (gen !== generation) return;
						next = r.next;
						previous = r.previous ?? null;
					})
					.catch(() => {});
			}
		} catch (e) {
			if (gen === generation) fail(e);
		}
	}

	async function start(sel: Selection, at: number, gen = generation, fallback = false): Promise<void> {
		if (!item) return;
		const soitin = fallback ? 'selain' : kaytettavaSoitin();
		if (soitin === 'kysy') {
			// 0.34.0 (päätös 14.12.2026, A): ensimmäisellä toistolla kysytään kerran, missä video toistetaan.
			odottaaValintaa = { sel, at, gen };
			phase = 'valinta';
			waiting = false;
			return;
		}
		const natiivi = soitin !== 'selain';
		const caps = fallback ? minimalCaps(detectCaps()) : natiivi ? { ...toistoCaps(), natiivi: true } : toistoCaps();
		const body: PlaybackStartBody = { caps, qualityHome: getQuality('koti'), qualityAway: getQuality('ulkona') };
		if (quality) body.quality = quality;
		if (sel.audioIndex != null) body.audioIndex = sel.audioIndex;
		if (sel.valittu && sel.audioIndex != null) body.audioChosen = true;
		if (sel.subtitleIndex != null) body.subtitleIndex = sel.subtitleIndex;
		const r = await post<PlaybackStart>(`/api/playback/${item.id}`, body);
		if (gen !== generation) return;
		pb = r;
		if (r.mediaSourceId && r.mediaSourceId !== esikatseluLahde) haeEsikatselu(item.id, r.mediaSourceId);
		if (r.mediaSourceId && r.mediaSourceId !== kohtauksetLahde) haeKohtaukset(item.id, r.mediaSourceId);
		audioIndex = sel.audioIndex ?? r.defaultAudioIndex;
		// beta.43.4: ilmoitus vain ytimen omasta valinnasta (ei käyttäjän valitsemasta raidasta eikä laadun vaihdosta).
		if (sel.audioIndex == null && r.audioNotice) naytaAaniIlmoitus(r.audioNotice);
		const chosen = sel.subtitleIndex !== undefined ? (sel.subtitleIndex ?? -1) : (r.defaultSubtitleIndex ?? -1);
		subIndex = chosen;
		burned = r.kind !== 'direct' && r.subtitles.some((s) => s.index === chosen && s.kind === 'burn') ? chosen : null;
		if (r.durationTicks) duration = r.durationTicks / TICKS;
		reportedStart = false;
		reportedStop = false;
		aaniTarkistettu = false;
		aaniToistettu = 0;
		aaniEdellinen = null;
		if (soitin === 'upotettu') {
			await kaynnistaUpotettu(r, at, gen);
			return;
		}
		if (natiivi) {
			await kaynnistaMpv(r, at, gen);
			return;
		}
		await attach(r, at, gen);
		if (gen === generation) phase = 'ready';
	}

	/** 0.22.0: toisto mpv-ikkunassa. mpv lukee tiedoston itse; sivu raportoi kohdan ytimelle kuten tavallisesti. */
	async function kaynnistaMpv(r: PlaybackStart, at: number, gen: number): Promise<void> {
		const audio = r.audioTracks.findIndex((a) => a.index === (audioIndex ?? r.defaultAudioIndex));
		const tekstitykset = r.subtitles.filter((s) => s.kind === 'text' && s.url).map((s) => absoluuttinen(s.assUrl ?? s.url!));
		await toistaMpv({ url: absoluuttinen(r.url), otsikko: subtitleLine ? `${title} – ${subtitleLine}` : title, alku: at, aid: audio >= 0 ? audio + 1 : undefined, tekstitykset, sid: r.mpvTekstitys ?? undefined });
		if (gen !== generation) return;
		mpvAika = at;
		mpvTauko = false;
		mpvRaportoitu = Date.now();
		phase = 'mpv';
		waiting = false;
		reportedStart = true;
		report('start');
		pysaytaMpvSeuranta();
		mpvAjastin = setInterval(async () => {
			const tila = await mpvTila();
			if (gen !== generation || !tila) return;
			if (tila.kaynnissa) {
				mpvAika = tila.aika;
				mpvTauko = tila.tauko;
				time = tila.aika;
				if (tila.kesto > 0) duration = tila.kesto;
				if (Date.now() - mpvRaportoitu > 10_000) {
					mpvRaportoitu = Date.now();
					report('progress');
				}
				return;
			}
			pysaytaMpvSeuranta();
			if (tila.aika > 0) mpvAika = tila.aika;
			reportStop(!!tila.virhe && mpvAika < 1);
			if (tila.virhe && mpvAika < 1) {
				failure = t.player.mpvFailed;
				phase = 'error';
				return;
			}
			exit();
		}, 2000);
	}

	/** 0.34.0: valinta ensimmäisellä toistolla (ei sisäistä toistoa: Windows, Mac tai Linux ilman libmpv:tä). */
	function valitseSoitin(s: Soitin): void {
		asetaSoitin(s);
		const o = odottaaValintaa;
		odottaaValintaa = null;
		if (!o || o.gen !== generation) return;
		phase = 'loading';
		waiting = true;
		start(o.sel, o.at, o.gen).catch((e) => o.gen === generation && fail(e));
	}

	/** 0.34.0 (päätös 14.12.2026, C Linuxilla): mpv toistaa tämän ikkunan alla; sivu näyttää ohjaimet ja raportoi kohdan. */
	async function kaynnistaUpotettu(r: PlaybackStart, at: number, gen: number): Promise<void> {
		const audio = r.audioTracks.findIndex((a) => a.index === (audioIndex ?? r.defaultAudioIndex));
		const tekstiRaidat = r.subtitles.filter((s) => s.kind === 'text' && s.url);
		const tekstitykset = tekstiRaidat.map((s) => absoluuttinen(s.assUrl ?? s.url!));
		const valittu = tekstiRaidat.findIndex((s) => s.index === subIndex);
		upotusAaniNimet = r.audioTracks.map(audioLabel);
		upotusTekstiNimet = tekstiRaidat.map(subLabel);
		await toistaUpotettu({
			url: absoluuttinen(r.url),
			otsikko: subtitleLine ? `${title} – ${subtitleLine}` : title,
			alku: at,
			aid: audio >= 0 ? audio + 1 : undefined,
			tekstitykset,
			sid: r.mpvTekstitys ?? undefined,
			teksti: valittu >= 0 ? valittu : undefined,
			eiTekstia: subIndex < 0,
			// 0.40.0: soitinpaneeli (MPRIS)
			alaotsikko: subtitleLine ?? (item?.year ? String(item.year) : undefined),
			kuva: item ? kuvaPaneeliin(item) : undefined,
			seuraava: !!next
		});
		if (gen !== generation) return;
		mpvAika = at;
		mpvTauko = false;
		mpvRaportoitu = Date.now();
		upotus = null;
		phase = 'upotettu';
		waiting = false;
		reportedStart = true;
		report('start');
		pysaytaMpvSeuranta();
		mpvAjastin = setInterval(async () => {
			const tila = await upotusTila();
			if (gen !== generation || !tila) return;
			upotus = tila;
			if (tila.kaynnissa) {
				mpvAika = tila.aika;
				mpvTauko = tila.tauko;
				time = tila.aika;
				if (tila.kesto > 0) duration = tila.kesto;
				if (Date.now() - mpvRaportoitu > 10_000) {
					mpvRaportoitu = Date.now();
					report('progress');
				}
				return;
			}
			pysaytaMpvSeuranta();
			const epaonnistui = !!tila.virhe && mpvAika < 1;
			reportStop(epaonnistui);
			if (epaonnistui) {
				failure = t.player.upotusFailed;
				phase = 'error';
				return;
			}
			exit();
		}, 500);
	}

	function lopetaUpotettu(): void {
		pysaytaMpvSeuranta();
		lopetaUpotus();
		reportStop();
		exit();
	}

	function upotettuSelaimeen(): void {
		asetaSoitin('selain');
		retry();
	}

	function pysaytaMpvSeuranta(): void {
		if (mpvAjastin) clearInterval(mpvAjastin);
		mpvAjastin = null;
	}

	function toistaSelaimessa(): void {
		asetaSoitin('selain');
		pysaytaMpvSeuranta();
		const at = mpvAika;
		lopetaMpv();
		reportStop();
		const g = ++generation;
		phase = 'loading';
		start({ audioIndex, subtitleIndex: subIndex }, at, g).catch((e) => g === generation && fail(e));
	}

	function lopetaMpvToisto(): void {
		pysaytaMpvSeuranta();
		lopetaMpv();
		reportStop();
		exit();
	}

	async function attach(r: PlaybackStart, at: number, gen: number): Promise<void> {
		const el = video;
		if (!el) return;
		destroyHls();
		waiting = true;
		pendingSeek = 0;
		if (r.kind === 'hls') {
			const Hls = (await import('hls.js/light')).default;
			if (gen !== generation) return;
			if (Hls.isSupported()) {
				let networkRetries = 0;
				let mediaRetries = 0;
				const h = new Hls({ startPosition: at, maxBufferLength: 30, maxMaxBufferLength: 90, backBufferLength: 30 });
				hls = h;
				h.on(Hls.Events.ERROR, (_ev, data) => {
					if (!data.fatal) return;
					note('soitin', `hls ${data.type} ${data.details}`);
					if (data.type === Hls.ErrorTypes.NETWORK_ERROR && networkRetries++ < 3) {
						setTimeout(() => h.startLoad(), 1500);
						return;
					}
					const codecError = /codec/i.test(String(data.details));
					if (data.type === Hls.ErrorTypes.MEDIA_ERROR && !codecError && mediaRetries++ < 1) {
						h.recoverMediaError();
						return;
					}
					if (data.type === Hls.ErrorTypes.MEDIA_ERROR && !triedFallback) {
						// beta.14: HEVC kulkee nyt muuntamatta fMP4-paloina. Jos selain ei
						// sittenkään osaa sitä, pyydetään muunnos H.264:ksi samasta kohdasta.
						triedFallback = true;
						const at = el.currentTime || 0;
						const g = ++generation;
						reportStop();
						start({ audioIndex, subtitleIndex: subIndex }, at, g, true).catch((e) => g === generation && fail(e));
						return;
					}
					fail(new Error(data.details));
				});
				h.loadSource(r.url);
				h.attachMedia(el);
				return;
			}
		}
		// Suora toisto ja selaimen oma HLS (Safari): aloituskohta asetetaan metatietojen jälkeen.
		pendingSeek = at;
		el.src = r.url;
		el.load();
	}

	function destroyHls(): void {
		if (hls) {
			hls.destroy();
			hls = null;
		}
	}

	function teardown(): void {
		clearTimeout(alkuKorttiTimer);
		pysaytaAlkuVideo();
		alku = null;
		paaOdottaa = false;
		stopCountdown();
		ending = null;
		reportStop();
		destroyHls();
		if (mpvAjastin) {
			pysaytaMpvSeuranta();
			if (phase === 'upotettu') lopetaUpotus();
			else lopetaMpv();
		}
		if (video) {
			video.pause();
			video.removeAttribute('src');
			video.load();
		}
		pb = null;
		releaseWakeLock();
	}

	function fail(e: unknown): void {
		const code = e instanceof ApiError ? e.code : '';
		note('soitin', `toisto epäonnistui: ${e instanceof ApiError ? `${e.status} ${e.code}` : e instanceof Error ? e.message : String(e)}`);
		failure = code === 'engine_unavailable' ? t.app.engineDown : t.player.failedHint;
		phase = 'error';
		waiting = false;
		reportStop(true);
		destroyHls();
	}

	async function restart(sel: Selection): Promise<void> {
		const at = video?.currentTime ?? 0;
		const gen = ++generation;
		reportStop();
		phase = 'loading';
		try {
			await start(sel, at, gen);
		} catch (e) {
			if (gen === generation) fail(e);
		}
	}

	function retry(): void {
		if (item && phase === 'error') {
			triedFallback = false;
			restart({ audioIndex, subtitleIndex: subIndex });
		} else {
			begin(id);
		}
	}

	// ------------------------------------------------------------------ alkuteema (beta.48)

	async function haeAlkuteema(d: ItemDetail): Promise<Alkuteema | null> {
		const q = new URLSearchParams({ laji: d.type });
		if (d.type === 'episode' && d.seriesId) q.set('sarja', d.seriesId);
		const aikaraja = new Promise<null>((ok) => setTimeout(() => ok(null), 1500));
		try {
			return await Promise.race([get<Alkuteema>(`/api/items/${d.id}/alkuteema?${q}`), aikaraja]);
		} catch {
			return null;
		}
	}

	function aloitaAlku(a: Alkuteema): void {
		paaOdottaa = false;
		if (a.video) {
			alku = { vaihe: 'video', data: a };
			tick().then(() => {
				const el = alkuVideo;
				if (!el || alku?.vaihe !== 'video') return;
				if (video) {
					el.volume = video.volume;
					el.muted = video.muted;
				}
				el.src = a.video!.url;
				el.play().catch(() => seuraavaAlku());
				alkuOhita?.focus();
			});
		} else if (a.kortti) {
			naytaKortti(a);
		}
	}

	function naytaKortti(a: Alkuteema): void {
		alku = { vaihe: 'kortti', data: a };
		clearTimeout(alkuKorttiTimer);
		alkuKorttiTimer = setTimeout(() => lopetaAlku(), Math.max(3, a.kortti?.kesto ?? 6) * 1000);
		tick().then(() => alkuOhita?.focus());
	}

	/** Video loppui tai ohitettiin: kortti, jos on, muuten pääkohde. */
	function seuraavaAlku(): void {
		if (!alku) return;
		if (alku.vaihe === 'video' && alku.data.kortti) {
			pysaytaAlkuVideo();
			naytaKortti(alku.data);
		} else {
			lopetaAlku();
		}
	}

	function pysaytaAlkuVideo(): void {
		if (alkuVideo) {
			alkuVideo.pause();
			alkuVideo.removeAttribute('src');
			alkuVideo.load();
		}
	}

	function lopetaAlku(): void {
		clearTimeout(alkuKorttiTimer);
		if (!alku) return;
		pysaytaAlkuVideo();
		alku = null;
		if (video && (paaOdottaa || video.readyState >= 1)) {
			paaOdottaa = false;
			video.play().catch(() => {
				paused = true;
				waiting = false;
			});
		}
		poke();
		tick().then(() => playButton?.focus());
	}

	// ------------------------------------------------------------------ videon tapahtumat

	function onLoadedMetadata(): void {
		if (!video) return;
		if (pendingSeek > 0) {
			video.currentTime = pendingSeek;
			pendingSeek = 0;
		}
		if (Number.isFinite(video.duration) && video.duration > 0) duration = video.duration;
		applyTracks();
		if (alku) {
			// beta.48: alkuteema on kesken; pääkohde odottaa valmiina.
			paaOdottaa = true;
			waiting = false;
			return;
		}
		video.play().catch(() => {
			// Selain esti automaattisen toiston: käyttäjä painaa Toista.
			paused = true;
			waiting = false;
		});
	}

	function onPlaying(): void {
		stalls.playing();
		tarkistaMykistys();
		waiting = false;
		paused = false;
		if (!reportedStart) {
			reportedStart = true;
			report('start');
		}
		acquireWakeLock();
		poke();
	}

	function onPause(): void {
		paused = true;
		visible = true;
		if (reportedStart && !reportedStop) report('progress');
		releaseWakeLock();
	}

	function onTimeUpdate(): void {
		if (!video) return;
		time = video.currentTime;
		tarkistaAani();
		// beta.46: automaattinen ohitus kerran segmenttiä kohden (Peru palaa alkuun, eikä samaa ohiteta uudelleen).
		const s = nykyinenSegmentti;
		if (s && ohitustapa(s) === 'skip' && remoteState === 'disconnected' && !ohitetut.has(s.start)) {
			ohitetut.add(s.start);
			ohitaSegmentti(s, true);
		}
	}

	function ohitaSegmentti(s: Segmentti, automaattinen = false): void {
		ohitetut.add(s.start);
		const paluu = video?.currentTime ?? s.start;
		note('soitin', `${automaattinen ? 'ohitettiin itsestään' : 'ohitettiin'} ${s.kind} ${Math.round(s.start)}–${Math.round(s.end)} s`);
		seekTo(s.end);
		if (automaattinen) {
			peruttava = { paluu, kind: s.kind };
			clearTimeout(peruttavaTimer);
			peruttavaTimer = setTimeout(() => (peruttava = null), 7000);
		}
		poke();
	}

	function peruOhitus(): void {
		if (!peruttava) return;
		seekTo(peruttava.paluu);
		peruttava = null;
		clearTimeout(peruttavaTimer);
		poke();
	}

	function ohitusTeksti(kind: Segmentti['kind']): string {
		if (kind === 'mainos') return t.player.skipAd;
		if (kind === 'alkutunnus') return t.player.skipIntro;
		if (kind === 'lopputekstit') return t.player.skipOutro;
		return t.player.skipRecap;
	}

	function onDurationChange(): void {
		if (video && Number.isFinite(video.duration) && video.duration > 0) duration = video.duration;
	}

	function onProgress(): void {
		if (!video || !video.buffered.length) return;
		const t0 = video.currentTime;
		for (let i = 0; i < video.buffered.length; i++) {
			if (video.buffered.start(i) <= t0 + 0.5 && video.buffered.end(i) >= t0) {
				bufferedEnd = video.buffered.end(i);
				return;
			}
		}
	}

	function onVolumeChange(): void {
		if (!video) return;
		volume = video.volume;
		muted = video.muted;
		if (mykistysVihje && !muted && volume >= HILJAINEN) mykistysVihje = null;
		try {
			localStorage.setItem('media.aani', JSON.stringify({ volume, muted }));
		} catch {
			/* ei tallennusta */
		}
	}

	function onEnded(): void {
		reportStop();
		releaseWakeLock();
		if (next && !nextDismissed) showEnding();
		else {
			paused = true;
			visible = true;
			void kysyArvio();
		}
	}

	// 1.18 / 0.33.0 (M10; päätös 12.12.2026): arvio kysytään, kun katselu päättyy eikä seuraavaa jaksoa ole.
	// Elokuvalle kysytään elokuvan arvio, sarjan viimeisen jakson jälkeen sarjan arvio. Jo arvioitua ei kysytä.
	let arvioKysely = $state<{ itemId: string; nimi: string } | null>(null);
	let arvioArvo = $state<Arvo | null>(null);
	let arvioKiitos = $state(false);
	let arvioAjastin: ReturnType<typeof setTimeout> | undefined;

	async function kysyArvio(): Promise<void> {
		const d = item;
		if (!d) return;
		try {
			let kohde: { id: string; name: string; omaArvio?: Arvo | null } | null = null;
			if (d.type === 'movie') kohde = d;
			else if (d.type === 'episode' && d.seriesId) kohde = await get<ItemDetail>(`/api/items/${d.seriesId}`);
			// undefined = arviot eivät koske tätä profiilia tai kohdetta; muu kuin null = jo arvioitu.
			if (!kohde || kohde.omaArvio !== null || item?.id !== d.id) return;
			arvioArvo = null;
			arvioKiitos = false;
			arvioKysely = { itemId: kohde.id, nimi: kohde.name };
			clearTimeout(arvioAjastin);
			arvioAjastin = setTimeout(suljeArvio, 30_000);
		} catch {
			/* ei kyselyä */
		}
	}

	function suljeArvio(): void {
		clearTimeout(arvioAjastin);
		arvioKysely = null;
	}

	function arvioitu(a: Arvo | null): void {
		if (a == null) return;
		arvioKiitos = true;
		clearTimeout(arvioAjastin);
		arvioAjastin = setTimeout(suljeArvio, 1800);
	}

	/** Jakso loppui: Seuraavaksi-ruutu laskurilla, tai kolmen itsestään alkaneen jälkeen kysymys. */
	function showEnding(): void {
		stopCountdown();
		countdown = soitin.countdown;
		ending = chain >= STILL_WATCHING_AFTER ? 'ask' : soitin.autoplay ? 'countdown' : 'manual';
		if (ending === 'countdown') {
			countdownTimer = setInterval(() => {
				countdown -= 1;
				if (countdown <= 0) {
					stopCountdown();
					goNext(true);
				}
			}, 1000);
		}
		tick().then(() => continueButton?.focus());
	}

	function stopCountdown(): void {
		clearInterval(countdownTimer);
		countdownTimer = undefined;
	}

	function backToMenu(): void {
		stopCountdown();
		ending = null;
		goto('/');
	}

	function onVideoError(): void {
		if (video?.error) note('soitin', `video-elementin virhe ${video.error.code}${video.error.message ? `: ${video.error.message}` : ''}`);
		if (!pb || hls || phase === 'error') return;
		if (!triedFallback) {
			// Selain ei osannutkaan toistaa tiedostoa: pyydetään muunnos lennossa.
			triedFallback = true;
			const at = video?.currentTime || pendingSeek || 0;
			const gen = ++generation;
			reportStop();
			start({ audioIndex, subtitleIndex: subIndex }, at, gen, true).catch((e) => gen === generation && fail(e));
			return;
		}
		fail(new Error('media'));
	}

	/**
	 * beta.69 (vikailmoitus 93a14056): suorassa toistossa selain voi näyttää kuvan ja ohittaa hiljaa ääniraidan,
	 * jota se ei osaa purkaa (Chrome Windowsilla E-AC-3). Ydin pyytää nyt muunnoksen, kun raidan koodekki puuttuu
	 * laitteen kyvyistä; tämä on varmistus sille, että selain kertoo kykynsä väärin. Kun kuvaa on purettu mutta
	 * ääntä ei lainkaan neljän sekunnin toiston aikana, sama kohta pyydetään uudelleen niin, että ääni muunnetaan.
	 * Puretut tavut kertovat vain Chromium- ja WebKit-selaimet; muissa tarkistusta ei tehdä.
	 */
	let aaniTarkistettu = false;
	let aaniToistettu = 0;
	let aaniEdellinen: number | null = null;

	function tarkistaAani(): void {
		const el = video as (HTMLVideoElement & { webkitAudioDecodedByteCount?: number; webkitVideoDecodedByteCount?: number }) | undefined;
		if (aaniTarkistettu || !el || !pb || pb.kind === 'hls' || triedFallback) return;
		if (typeof el.webkitAudioDecodedByteCount !== 'number' || typeof el.webkitVideoDecodedByteCount !== 'number' || !pb.audioTracks.length) {
			aaniTarkistettu = true;
			return;
		}
		// Mykistettynä, tauolla tai etätoistossa ei mitata (aika ei kerry); kelaus ei kerrytä aikaa.
		if (el.paused || el.muted || el.volume === 0 || remoteState !== 'disconnected') {
			aaniEdellinen = null;
			return;
		}
		const nyt = el.currentTime;
		if (aaniEdellinen !== null && nyt > aaniEdellinen && nyt - aaniEdellinen < 1.5) aaniToistettu += nyt - aaniEdellinen;
		aaniEdellinen = nyt;
		if (aaniToistettu < 4) return;
		aaniTarkistettu = true;
		if (el.webkitAudioDecodedByteCount > 0 || el.webkitVideoDecodedByteCount === 0) return;
		const raita = pb.audioTracks.find((a) => a.index === audioIndex) ?? pb.audioTracks[0];
		const poistettu = merkitseToimimaton(raita.codec);
		note(
			'soitin',
			`ääntä ei purettu ${Math.round(aaniToistettu)} s:n toiston aikana (raita ${raita.index} ${raita.codec ?? 'tuntematon'}); pyydetään ${poistettu ? 'äänen' : 'toiston'} muunnos`
		);
		triedFallback = true;
		const gen = ++generation;
		reportStop();
		start({ audioIndex, subtitleIndex: subIndex }, nyt, gen, !poistettu).catch((e) => gen === generation && fail(e));
	}

	// ------------------------------------------------------------------ vikailmoitus (beta.12)

	/** Soittimen tila ilmoitushetkellä: mitä toistettiin, missä kohdassa ja millä tavalla. */
	function snapshot(wasPlaying: boolean): Record<string, unknown> {
		return {
			kohde: item ? { id: item.id, tyyppi: item.type, nimi: title, jakso: subtitleLine || undefined } : { id },
			vaihe: phase,
			virhe: phase === 'error' ? failure : undefined,
			toistossa: wasPlaying,
			kohta_s: Math.round(video?.currentTime ?? time),
			kesto_s: Math.round(duration),
			puskuri_s: Math.max(0, Math.round(bufferedEnd - time)),
			tapa: pb?.playMethod,
			muoto: pb?.kind,
			sailio: pb?.container ?? undefined,
			muunnoksen_syyt: pb?.transcodeReasons ?? undefined,
			hlsjs: !!hls,
			varapolku: triedFallback,
			kuva: video && video.videoWidth ? `${video.videoWidth}×${video.videoHeight}` : undefined,
			videoVirhe: video?.error ? { koodi: video.error.code, viesti: video.error.message || undefined } : undefined,
			valmiustila: video?.readyState,
			tekstitys: subIndex >= 0 ? subIndex : undefined,
			poltettu: burned ?? undefined,
			aani: audioIndex ?? undefined,
			kokoruutu: fullscreen,
			...stalls.summary(),
			...playbackQuality(video, hls)
		};
	}

	function reportBug(): void {
		const wasPlaying = !!video && !video.paused;
		const snap = snapshot(wasPlaying);
		video?.pause();
		menu = null;
		// Lomake avautuu sivun päälle: kokoruututila suljetaan, jotta se näkyy kaikissa selaimissa.
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
		bugReport.open('elokuva', { itemId: item?.id ?? (id || null), snapshot: snap });
	}

	// ------------------------------------------------------------------ raportointi

	function report(event: 'start' | 'progress' | 'stop', keepalive = false, failed = false): void {
		if (!pb || !item) return;
		api(
			'POST',
			'/api/playback/report',
			{
				event,
				itemId: item.id,
				mediaSourceId: pb.mediaSourceId,
				playSessionId: pb.playSessionId,
				positionTicks: Math.round((phase === 'mpv' || phase === 'upotettu' ? mpvAika : (video?.currentTime ?? 0)) * TICKS),
				isPaused: phase === 'mpv' || phase === 'upotettu' ? mpvTauko : (video?.paused ?? true),
				audioIndex: audioIndex ?? undefined,
				subtitleIndex: subIndex >= 0 ? subIndex : undefined,
				playMethod: pb.playMethod,
				failed: failed || undefined,
				etalaite: remoteState === 'connected' ? remoteKind() : undefined
			},
			{ keepalive }
		).catch(() => {});
	}

	function reportStop(failed = false): void {
		if (!pb || reportedStop) return;
		reportedStop = true;
		report('stop', true, failed);
	}

	// ------------------------------------------------------------------ ohjaimet

	function poke(): void {
		visible = true;
		clearTimeout(hideTimer);
		hideTimer = setTimeout(() => {
			if (!paused && menu === null && scrub === null) visible = false;
		}, 3500);
	}

	function onVideoPointerDown(e: PointerEvent): void {
		pointerType = e.pointerType;
		hiddenAtPointer = !chromeVisible;
	}

	/** Kuvan napautus: valikko kiinni; kosketuksella ensin näytetään ohjaimet. */
	function onVideoClick(): void {
		if (menu) {
			closeMenu();
			return;
		}
		if (pointerType === 'touch' && hiddenAtPointer) {
			poke();
			return;
		}
		toggle();
	}

	function toggle(): void {
		if (!video || phase !== 'ready') return;
		if (video.paused) video.play().catch(() => {});
		else video.pause();
	}

	function seekTo(s: number): void {
		if (!video) return;
		const d = duration || video.duration || 0;
		video.currentTime = Math.max(0, d ? Math.min(s, d - 0.5) : s);
		time = video.currentTime;
		if (reportedStart) report('progress');
	}

	function seekBy(delta: number): void {
		seekTo((video?.currentTime ?? 0) + delta);
		poke();
		if (video) kurkistaHetkeksi(video.currentTime);
	}

	// ------------------------------------------------------------------ esikatselu (beta.49)

	/** Esikatselukuvat taustalla; puuttuminen tai virhe ei estä toistoa (näkyy pelkkä aika). */
	function haeEsikatselu(id: string, lahde: string): void {
		esikatseluLahde = lahde;
		esikatselu = null;
		get<{ trickplay: Esikatselu | null }>(`/api/items/${id}/trickplay?lahde=${encodeURIComponent(lahde)}`)
			.then((r) => {
				if (item?.id === id && esikatseluLahde === lahde) esikatselu = r.trickplay ?? null;
			})
			.catch(() => {});
	}

	/** 1.5: kohtaukset taustalla; puuttuminen tai virhe vain piilottaa napin. */
	function haeKohtaukset(id: string, lahde: string): void {
		kohtauksetLahde = lahde;
		kohtaukset = null;
		get<Kohtaukset>(`/api/items/${id}/kohtaukset?lahde=${encodeURIComponent(lahde)}`)
			.then((r) => {
				if (item?.id === id && kohtauksetLahde === lahde) kohtaukset = r.kohtaukset.length ? r : null;
			})
			.catch(() => {});
	}

	function kohtauksenNimi(k: Kohtaus, i: number): string {
		return k.nimi ?? (k.rooli ? t.player.sceneRole[k.rooli] : t.player.scene(i + 1));
	}

	/** Kohtauksen valinta: kelaus alkuun ja toisto jatkuu (valinta on käyttäjän ele, joten toisto saa alkaa). */
	function valitseKohtaus(k: Kohtaus): void {
		menu = null;
		seekTo(k.alku);
		if (video?.paused) video.play().catch(() => {});
		poke();
		controlsEl?.querySelector<HTMLButtonElement>('[data-menu="kohtaukset"]')?.focus();
	}

	/** Hiiren kohta aikajanalla → aika. Nupin keskikohta kulkee 7 px reunoista (nuppi 14 px), kuten selaimen arvo. */
	function kurkistaKohdasta(e: PointerEvent): void {
		if (!duration || phase !== 'ready' || e.pointerType === 'touch') return;
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const osuus = Math.min(1, Math.max(0, (e.clientX - r.left - 7) / Math.max(1, r.width - 14)));
		clearTimeout(kurkistusTimer);
		kurkistus = { aika: osuus * duration, osuus };
	}

	/** Näppäinkelaus ja kelauspainikkeet: kohta näkyy hetken. */
	function kurkistaHetkeksi(aika: number, ms = 1200): void {
		if (!duration || phase !== 'ready') return;
		clearTimeout(kurkistusTimer);
		kurkistus = { aika, osuus: Math.min(1, Math.max(0, aika / duration)) };
		kurkistusTimer = setTimeout(() => (kurkistus = null), ms);
	}

	function lopetaKurkistus(): void {
		clearTimeout(kurkistusTimer);
		kurkistus = null;
	}

	function toggleMute(): void {
		if (video) video.muted = !video.muted;
	}

	function setVolume(v: number): void {
		if (!video) return;
		video.volume = v;
		video.muted = v === 0;
	}

	function toggleFullscreen(): void {
		if (document.fullscreenElement) {
			document.exitFullscreen().catch(() => {});
		} else if (shell?.requestFullscreen) {
			shell.requestFullscreen().catch(() => {});
		} else {
			(video as HTMLVideoElement & { webkitEnterFullscreen?: () => void })?.webkitEnterFullscreen?.();
		}
	}

	// 1.6: tekstityksen ajoitus (ms; positiivinen = teksti myöhemmin). Ydin siirtää WebVTT:n ajat (`siirto`),
	// valinta tallentuu vain tälle laitteelle ja tälle kohteelle.
	const SIIRTO_ASKEL = 250;
	const SIIRTO_RAJA = 60_000;
	let tekstiSiirto = $state(0);
	const siirtoAvain = (itemId: string): string => `media.tekstisiirto.${itemId}`;

	function lueSiirto(itemId: string): number {
		try {
			const n = Number(localStorage.getItem(siirtoAvain(itemId)));
			return Number.isFinite(n) ? Math.max(-SIIRTO_RAJA, Math.min(SIIRTO_RAJA, Math.round(n))) : 0;
		} catch {
			return 0;
		}
	}

	async function asetaSiirto(ms: number): Promise<void> {
		tekstiSiirto = Math.max(-SIIRTO_RAJA, Math.min(SIIRTO_RAJA, Math.round(ms)));
		try {
			if (tekstiSiirto === 0) localStorage.removeItem(siirtoAvain(id));
			else localStorage.setItem(siirtoAvain(id), String(tekstiSiirto));
		} catch {
			/* yksityinen selaus: valinta pätee vain tämän toiston ajan */
		}
		assPiirto?.siirto(tekstiSiirto);
		await tick();
		applyTracks();
	}

	const siirretty = (url: string): string => (tekstiSiirto ? `${url}${url.includes('?') ? '&' : '?'}siirto=${tekstiSiirto}` : url);
	const siirtoTeksti = $derived(
		`${tekstiSiirto > 0 ? '+' : tekstiSiirto < 0 ? '−' : ''}${(Math.abs(tekstiSiirto) / 1000).toLocaleString(dateLocale, { minimumFractionDigits: 2, maximumFractionDigits: 2 })} s`
	);
	/** Ajoitusta voi säätää, kun valittuna on tekstimuotoinen tekstitys (kuvaan poltettua ei voi siirtää). */
	const siirrettavissa = $derived(burned === null && textSubs.some((s) => s.index === subIndex));

	function applyTracks(): void {
		if (!video) return;
		for (const tt of Array.from(video.textTracks)) {
			// 0.17.0: ASS-raidan piirtää JASSUB; sen WebVTT-versio näytetään vain, jos piirto ei käynnistynyt.
			tt.mode = tt.id === `t${subIndex}` && assIndex !== subIndex ? 'showing' : 'disabled';
		}
	}

	// 0.17.0: ASS/SSA piirretään selaimessa alkuperäisenä (kyltit, sijainnit, tyylit), ei polteta kuvaan.
	let assPiirto: AssPiirto | undefined;
	let assIndex = $state<number | null>(null);
	const assToimimaton = new Set<string>();
	const assRaita = $derived(
		burned === null ? (pb?.subtitles.find((s) => s.index === subIndex && s.kind === 'text' && !!s.assUrl) ?? null) : null
	);
	$effect(() => {
		if (!video) return;
		const p = luoAssPiirto(video);
		assPiirto = p;
		return () => {
			p.poista();
			assPiirto = undefined;
			assIndex = null;
		};
	});
	$effect(() => {
		const raita = assRaita;
		const fontit = pb?.fonts ?? [];
		const p = assPiirto;
		if (!p) return;
		const url = raita?.assUrl && !assToimimaton.has(raita.assUrl) ? raita.assUrl : null;
		untrack(() => {
			p.siirto(tekstiSiirto);
			p.vaihda(url, fontit).then(async (ok) => {
				if (url !== (assRaita?.assUrl ?? null)) return;
				if (!ok && url) {
					assToimimaton.add(url);
					note('soitin', `ASS-piirto ei käynnistynyt (raita ${raita?.index}); näytetään WebVTT`);
				}
				assIndex = ok && url ? (raita?.index ?? null) : null;
				await tick();
				applyTracks();
			});
		});
	});

	async function chooseSubtitle(index: number): Promise<void> {
		closeMenu();
		if (index === subIndex) return;
		const target = pb?.subtitles.find((s) => s.index === index);
		if (target?.kind === 'burn' || burned !== null) {
			// Kuvatekstitys poltetaan kuvaan palvelimella: toisto alkaa uudelleen samasta kohdasta.
			await restart({ audioIndex, subtitleIndex: index });
			return;
		}
		subIndex = index;
		await tick();
		applyTracks();
	}

	/** beta.39: tekstitysten haku soittimesta. Kokoruudusta poistutaan ja toisto pysäytetään, koska ikkuna on sivun päällä. */
	let subTila = $state<TekstitysTila | null>(null);

	$effect(() => {
		const itemId = id;
		if (!item) return;
		loadTekstitysTila(itemId).then((s) => {
			if (itemId === id) subTila = s;
		});
	});

	async function openSubSearch(): Promise<void> {
		closeMenu();
		if (document.fullscreenElement) await document.exitFullscreen().catch(() => {});
		video?.pause();
		openTekstitys(id, title, 'fin', afterSubs);
	}

	async function afterSubs(changes: Muutos[]): Promise<void> {
		// Raitalista haetaan uudelleen samasta kohdasta; juuri lisätty tekstitys valitaan.
		await restart({ audioIndex, subtitleIndex: subIndex });
		const lang = changes.filter((c) => c.action === 'added').map((c) => c.language).pop();
		if (!lang || !pb) return;
		const fresh = pb.subtitles.filter((s) => s.kind === 'text' && s.language === lang).pop();
		if (fresh) await chooseSubtitle(fresh.index);
	}

	async function chooseAudio(index: number): Promise<void> {
		closeMenu();
		if (index === audioIndex) return;
		await restart({ audioIndex: index, subtitleIndex: subIndex, valittu: true });
	}

	async function chooseQuality(q: Quality): Promise<void> {
		closeMenu();
		if (q === (quality ?? pb?.quality?.setting)) return;
		quality = q;
		setQuality(q, pb?.quality?.remote ? 'ulkona' : 'koti');
		await restart({ audioIndex, subtitleIndex: subIndex });
	}

	function qualityLabel(q: Quality): string {
		if (q === 'original') return t.player.qualityOriginal;
		if (q === '1080p') return t.player.quality1080;
		if (q === '720p') return t.player.quality720;
		if (q === '480p') return t.player.quality480;
		return `${t.player.qualityAuto} (${t.player.qualityAutoHint(!!pb?.quality?.remote)})`;
	}

	async function openMenu(which: 'subs' | 'audio' | 'quality' | 'kohtaukset'): Promise<void> {
		menu = menu === which ? null : which;
		poke();
		await tick();
		const current = menuEl?.querySelector<HTMLButtonElement>('[aria-checked="true"]') ?? menuEl?.querySelector<HTMLButtonElement>('button');
		current?.focus();
	}

	function closeMenu(): void {
		const which = menu;
		menu = null;
		if (which) controlsEl?.querySelector<HTMLButtonElement>(`[data-menu="${which}"]`)?.focus();
	}

	/** `auto`: laskuri loppui ilman painallusta → ketju kasvaa; painallus nollaa ketjun. */
	function goNext(auto = false): void {
		if (!next) return;
		stopCountdown();
		reportStop();
		goto(`/katso/${next.id}${auto ? `?jatko=${chain + 1}` : ''}`, { replaceState: true });
	}

	/** 0.41.0: ääniraidan vaihto sovelluksen ikkunatoistossa (mpv:n aid = palvelimen raidan järjestys + 1): valinta
	 *  muistetaan sarjalle tai elokuvalle kuten selaimen soittimessa. */
	function muistaUpotettuAani(aid: number): void {
		const raita = pb?.audioTracks[aid - 1];
		if (!item || !raita) return;
		audioIndex = raita.index;
		put(`/api/items/${item.id}/aanivalinta`, { audioIndex: raita.index }).catch(() => {});
	}

	/** 0.41.0: edellinen jakso alusta. */
	function goPrevious(): void {
		if (!previous) return;
		stopCountdown();
		reportStop();
		goto(`/katso/${previous.id}?alusta=1`, { replaceState: true });
	}

	/** 0.41.0: luvut (vain oikeat luvut, ei viiden minuutin kohtauksia) aikajanalle ja edellinen/seuraava luku. */
	const luvut = $derived(kohtaukset?.laji === 'luvut' ? kohtaukset.kohtaukset : []);
	function edellinenLuku(): void {
		const i = nykyinenKohtaus;
		if (i < 0) return;
		// Luvun alussa (alle 3 s) edelliseen lukuun, muuten nykyisen luvun alkuun (kuten levysoittimissa).
		const k = time - luvut[i].alku > 3 || i === 0 ? luvut[i] : luvut[i - 1];
		seekTo(k.alku);
		poke();
	}
	function seuraavaLuku(): void {
		const k = luvut[nykyinenKohtaus + 1];
		if (!k) return;
		seekTo(k.alku);
		poke();
	}

	/** Televisioon siirrettäessä toisto jatkuu samasta kohdasta, samoilla raidoilla. */
	function castBody(): Record<string, unknown> {
		return {
			itemId: item?.id,
			startTicks: Math.round((video?.currentTime ?? 0) * TICKS),
			audioIndex: audioIndex ?? undefined,
			subtitleIndex: subIndex >= 0 ? subIndex : undefined
		};
	}

	/** Lähetyskohteen laji tilastoihin: WebKit (Safari, iOS) = AirPlay, muut = Google Cast. */
	function remoteKind(): 'Cast' | 'AirPlay' {
		return video && 'webkitShowPlaybackTargetPicker' in video ? 'AirPlay' : 'Cast';
	}

	function watchRemote(el: HTMLVideoElement): void {
		remoteDetach?.();
		const r = el.remote;
		if (!r) return;
		const onState = () => {
			remoteState = r.state;
			note('soitin', `etätoisto: ${r.state}`);
			if (r.state === 'connected') {
				// Laite aloitti: väliraportti kertoo tilastoille uuden laitteen heti.
				if (reportedStart && !reportedStop) report('progress');
				poke();
			}
		};
		r.addEventListener('connecting', onState);
		r.addEventListener('connect', onState);
		r.addEventListener('disconnect', onState);
		remoteDetach = () => {
			r.removeEventListener('connecting', onState);
			r.removeEventListener('connect', onState);
			r.removeEventListener('disconnect', onState);
			remoteDetach = null;
		};
	}

	/**
	 * beta.38: "Muu laite tässä verkossa". Selain näyttää oman laitevalikkonsa (Chrome: Cast,
	 * Safari: AirPlay). Lähetys vaatii, että videon lähde on osoite: hls.js:n MSE-lähde ei kelpaa,
	 * joten HLS vaihdetaan ensin selaimen omaan HLS-toistoon (Android-Chrome ja Safari osaavat).
	 * Jos valinta peruutetaan tai epäonnistuu, palataan hls.js:ään samasta kohdasta.
	 * Kutsu on käyttäjän painalluksesta: `prompt()` vaatii sen, eikä ennen sitä saa odottaa.
	 */
	async function remoteCast(): Promise<boolean | 'cancel'> {
		const el = video;
		const r = el?.remote;
		if (!el || !r || !pb) return false;
		const at = el.currentTime || 0;
		const switched = !!hls;
		if (switched) {
			if (!el.canPlayType('application/vnd.apple.mpegurl')) {
				note('soitin', 'etätoisto: selain ei toista HLS:ää ilman hls.js:ää');
				return false;
			}
			destroyHls();
			// beta.55: iPhonen Safarissa hls.js käyttää ManagedMediaSourcea ja asettaa siksi
			// `disableRemotePlayback = true` (hls.js 1.7 buffer-controller) eikä palauta sitä.
			// Silloin `prompt()` hylätään heti InvalidStateErrorilla (Hannun ilmoitus d1451857).
			// Osoitelähteelle etätoisto sallitaan uudelleen; hls.js asettaa sen takaisin, jos
			// valinta perutaan ja palataan hls.js:ään.
			el.disableRemotePlayback = false;
			el.removeAttribute('disableremoteplayback');
			for (const s of Array.from(el.querySelectorAll('source'))) s.remove();
			pendingSeek = at;
			el.src = pb.url;
			el.load();
		} else if (el.disableRemotePlayback) {
			el.disableRemotePlayback = false;
		}
		try {
			await r.prompt();
			note('soitin', `etätoisto: laite valittu (${remoteKind()})`);
			return true;
		} catch (e) {
			const name = e instanceof DOMException ? e.name : String(e);
			note('soitin', `etätoisto: ${name}`);
			if (switched && pb) {
				const gen = generation;
				await attach(pb, at, gen);
			}
			// NotAllowedError: valikko suljettiin valitsematta (Chrome); AbortError: peruutus.
			return name === 'AbortError' || name === 'NotAllowedError' ? 'cancel' : false;
		}
	}

	/** Oma toisto pysähtyy ja kohta tallentuu ennen kuin televisio aloittaa. */
	function handOver(): void {
		video?.pause();
		reportStop();
	}

	/** beta.63: avattu mainoskatkon ajaksi; suora lähetys ilmoittaa toisesta välilehdestä, kun ohjelma jatkuu. */
	const katkolta = $derived(page.url.searchParams.get('katko') === '1');
	let ohjelmaJatkuu = $state(false);
	$effect(() => {
		if (!katkolta || typeof BroadcastChannel === 'undefined') return;
		const k = new BroadcastChannel(KATKOKANAVA);
		k.onmessage = (e) => {
			if (e.data?.t !== 'jatkuu') return;
			ohjelmaJatkuu = true;
			video?.pause();
		};
		return () => k.close();
	});

	function takaisinLahetykseen(): void {
		reportStop();
		// Välilehti avattiin katkonäkymästä: suljetaan se, jolloin suora lähetys tulee esiin. Jos selain ei salli
		// sulkemista, palataan tavalliseen tapaan.
		window.close();
		setTimeout(exit, 400);
	}

	function exit(): void {
		reportStop();
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
		takaisin(item ? `/kohde/${item.seriesId ?? item.id}` : '/');
	}

	/** 0.17.0: kieli, raidan oma nimi ("Signs"), pakotettu/oletus/SDH, muoto ja erillinen tiedosto (palaute 6.12.2026:
	 *  "English" kahdesti ei kertonut, kumpi on kylttitekstitys). */
	function subLabel(s: SubtitleTrack): string {
		const kieli = language(s.language);
		const nimi = s.name?.trim();
		const omaNimi = nimi && (!kieli || nimi.toLowerCase() !== kieli.toLowerCase()) ? nimi : null;
		const base = [kieli, omaNimi].filter(Boolean).join(' – ') || s.title || '–';
		const tiedot = [
			s.isForced ? t.item.forcedTrack : null,
			s.isHearingImpaired ? t.player.subSdh : null,
			s.isDefault ? t.player.subDefault : null,
			s.format ? s.format.toUpperCase() : null,
			s.isExternal ? t.player.subExternal : null,
			s.kind === 'burn' ? t.player.burnIn : null
		].filter(Boolean);
		return [base, ...tiedot].join(' · ');
	}

	function audioLabel(a: AudioTrack): string {
		const base = language(a.language) ?? a.title ?? '–';
		// beta.43.3: kuvailutulkkaus (näkövammaisille) ja kommenttiraita erottuvat tavallisesta raidasta.
		const laji = a.kind === 'descriptive' ? ` – ${t.player.audioDescriptive}` : a.kind === 'commentary' ? ` – ${t.player.audioCommentary}` : '';
		const ch = a.channels === 6 ? ' 5.1' : a.channels === 8 ? ' 7.1' : a.channels === 2 ? ' stereo' : '';
		return `${base}${laji}${a.codec ? `, ${a.codec.toUpperCase()}` : ''}${ch}`;
	}

	/** beta.43.4 (päätös 7.11.2026, B1): ääni ei ole suomeksi eikä englanniksi → ilmoitus ja tekstityshaku painikkeesta. */
	let aaniIlmoitus = $state<{ language: string | null; wanted: string[] } | null>(null);
	let aaniTimer: ReturnType<typeof setTimeout> | undefined;
	const tekstitysKieli = $derived(soitin.prefs?.subtitleLanguage ?? 'fin');
	const sama = (a: string | null | undefined, b: string) => !!a && (a.toLowerCase() === b || a.toLowerCase().slice(0, 2) === b.slice(0, 2));
	const tekstitysPuuttuu = $derived(!!pb && !pb.subtitles.some((s) => sama(s.language, tekstitysKieli)));

	function naytaAaniIlmoitus(n: { language: string | null; wanted: string[] }): void {
		aaniIlmoitus = n;
		clearTimeout(aaniTimer);
		aaniTimer = setTimeout(() => (aaniIlmoitus = null), 15_000);
	}

	function aaniIlmoitusTeksti(n: { language: string | null; wanted: string[] }): string {
		const nimi = (c: string | null) => (c ? (t.item.languages[c]?.toLowerCase() ?? language(c)) : null);
		return t.player.audioNotice(nimi(n.language) ?? t.player.audioUnknownLanguage, n.wanted.map((w) => nimi(w) ?? w));
	}

	async function haeTekstitysIlmoituksesta(): Promise<void> {
		aaniIlmoitus = null;
		closeMenu();
		if (document.fullscreenElement) await document.exitFullscreen().catch(() => {});
		video?.pause();
		openTekstitys(id, title, tekstitysKieli, afterSubs);
	}

	/**
	 * beta.43.5 (vikailmoitus "Sound missing" 7.11.2026): mykistys säilyy selaimessa (media.aani) seuraaviin
	 * jaksoihin. Kun toisto alkaa mykistettynä tai lähes nollavoimakkuudella, näytetään kerran per kohde vihje.
	 * Käyttäjän itse toiston aikana tekemä mykistys ei näytä vihjettä.
	 */
	const HILJAINEN = 0.05;
	let mykistysVihje = $state<'muted' | 'low' | null>(null);
	let mykistysTarkistettu = false;
	let mykistysTimer: ReturnType<typeof setTimeout> | undefined;

	function tarkistaMykistys(): void {
		if (mykistysTarkistettu || !video) return;
		mykistysTarkistettu = true;
		if (!video.muted && video.volume >= HILJAINEN) return;
		mykistysVihje = video.muted ? 'muted' : 'low';
		note('soitin', `toisto alkoi ${video.muted ? 'mykistettynä' : 'lähes äänettömänä'} (voimakkuus ${Math.round(video.volume * 100)} %)`);
		clearTimeout(mykistysTimer);
		mykistysTimer = setTimeout(() => (mykistysVihje = null), 12_000);
	}

	function palautaAani(): void {
		if (video) {
			if (video.volume < HILJAINEN) video.volume = 0.8;
			video.muted = false;
			// beta.48: tallennus heti (volumechange tulee vasta myöhemmin; testin satunnainen virhe E5).
			try {
				localStorage.setItem('media.aani', JSON.stringify({ volume: video.volume, muted: false }));
			} catch {
				/* ei tallennusta */
			}
		}
		mykistysVihje = null;
		poke();
	}

	/** beta.43.3: soiko nyt kuvailutulkattu raita (valittu tai tiedoston ainoa). */
	const kuvailu = $derived(!!pb && pb.audioTracks.some((a) => a.index === audioIndex && a.kind === 'descriptive'));

	// ------------------------------------------------------------------ näppäimet

	function onKey(e: KeyboardEvent): void {
		// Vikailmoituksen lomake on auki: näppäimet kuuluvat sille, ei soittimelle. Tarkistus
		// ikkunasta eikä tilasta: tila nollautuu vasta close-tapahtumassa, ja sitä ennen painettu
		// Escape katosi (beta.15, testin satunnainen virhe).
		// Sama tekstityshaun ikkunalle (beta.39): Escape sulkee ikkunan, ei poistu soittimesta.
		if ((bugReport.isOpen || tekstitys.isOpen) && document.querySelector('dialog[open]')) return;
		if (e.altKey || e.ctrlKey || e.metaKey) return;
		const k = e.key;
		if (phase === 'upotettu' && upotettu) {
			// 0.34.0: mpv tässä ikkunassa: näppäimet ohjaavat sitä.
			if (k === ' ' || k === 'k' || k === 'MediaPlayPause') upotettu.vaihdaTauko();
			else if (k === 'ArrowLeft') upotettu.siirry(-10);
			else if (k === 'ArrowRight') upotettu.siirry(30);
			else if (k === 'ArrowUp') upotusOhjaa({ laji: 'voimakkuus', arvo: Math.min(130, (upotus?.voimakkuus ?? 100) + 5) });
			else if (k === 'ArrowDown') upotusOhjaa({ laji: 'voimakkuus', arvo: Math.max(0, (upotus?.voimakkuus ?? 100) - 5) });
			else if (k === 'f') upotettu.vaihdaKoko();
			else if (k === 'm') upotettu.vaihdaMykistys();
			else if (k === 'Escape' || k === 'GoBack' || k === 'BrowserBack' || k === 'Backspace') lopetaUpotettu();
			else return;
			e.preventDefault();
			e.stopPropagation();
			upotettu.nayta();
			return;
		}
		if (alku) {
			// beta.48: alkuteeman aikana Enter, välilyönti ja OK ohittavat, Takaisin poistuu soittimesta.
			e.preventDefault();
			e.stopPropagation();
			if (k === 'Escape' || k === 'GoBack' || k === 'BrowserBack' || k === 'Backspace') exit();
			else if (k === 'Enter' || k === ' ' || k === 'MediaPlayPause' || k === 'MediaFastForward' || k === 'MediaTrackNext') seuraavaAlku();
			else alkuOhita?.focus();
			return;
		}
		if (ending) {
			// Seuraavaksi-ruutu: kaksi painiketta, Takaisin = päävalikkoon. Enter ja välilyönti
			// kuuluvat painikkeelle, eivät soittimelle.
			if (k === 'Escape' || k === 'GoBack' || k === 'BrowserBack' || k === 'Backspace') {
				e.preventDefault();
				e.stopPropagation();
				backToMenu();
			} else if (k.startsWith('Arrow')) {
				e.preventDefault();
				e.stopPropagation();
				(document.activeElement === continueButton ? menuButton : continueButton)?.focus();
			}
			return;
		}
		const active = document.activeElement as HTMLElement | null;
		const inControls = !!active && (controlsEl?.contains(active) || menuEl?.contains(active));
		const wasHidden = !chromeVisible;
		const take = () => {
			e.preventDefault();
			e.stopPropagation();
		};

		if (k === 'Escape' || k === 'GoBack' || k === 'BrowserBack' || k === 'Backspace') {
			take();
			if (menu) closeMenu();
			else exit();
			return;
		}
		if (k === ' ' || k === 'k' || k === 'MediaPlayPause') {
			take();
			toggle();
			poke();
			return;
		}
		if (k === 'MediaPlay' || k === 'MediaPause') {
			take();
			if (k === 'MediaPlay') video?.play().catch(() => {});
			else video?.pause();
			return;
		}
		if (k === 'MediaFastForward' || k === 'l') {
			take();
			seekBy(k === 'l' ? 10 : 30);
			return;
		}
		if (k === 'MediaRewind' || k === 'j') {
			take();
			seekBy(-10);
			return;
		}
		if (k === 'MediaTrackNext' && next) {
			take();
			goNext();
			return;
		}
		if (k === 'MediaTrackPrevious' && previous) {
			take();
			goPrevious();
			return;
		}
		if (k === 'f') {
			take();
			toggleFullscreen();
			return;
		}
		if (k === 'm') {
			take();
			toggleMute();
			return;
		}
		if (k === 'Enter' && (wasHidden || !inControls)) {
			take();
			toggle();
			poke();
			return;
		}
		if (k.startsWith('Arrow')) {
			take();
			poke();
			const seekKey = k === 'ArrowLeft' || k === 'ArrowRight';
			const onSlider = active?.classList.contains('seek');
			if (seekKey && (wasHidden || !inControls || onSlider)) {
				seekBy(k === 'ArrowLeft' ? -10 : 10);
				return;
			}
			if (wasHidden || !inControls) {
				playButton?.focus();
				return;
			}
			moveFocus(k as Dir, menu && menuEl ? menuEl : controlsEl);
			return;
		}
		poke();
	}

	// ------------------------------------------------------------------ järjestelmä

	/** 0.40.0: kansikuva työpöydän soitinpaneeliin (saman palvelimen osoite). */
	function kuvaPaneeliin(d: ItemDetail): string | undefined {
		const art = sized(d.images.poster ?? d.images.still, 512);
		return art ? new URL(art, location.origin).href : undefined;
	}

	// 0.40.0: soitinpaneelin seuraava jakso ja lopetus (työpöytäsovellus, ikkunatoisto).
	$effect(() => {
		const voi = !!next;
		if (phase === 'upotettu') untrack(() => mediaSeuraava(voi));
	});

	function mediaTapahtuma(e: Event): void {
		const t = (e as CustomEvent<{ toiminto?: string }>).detail?.toiminto;
		if (phase !== 'upotettu') return;
		if (t === 'seuraava' && next) goNext();
		else if (t === 'lopeta') lopetaUpotettu();
	}

	function setMediaSession(d: ItemDetail): void {
		if (!('mediaSession' in navigator)) return;
		try {
			const art = sized(d.images.poster ?? d.images.still, 512);
			navigator.mediaSession.metadata = new MediaMetadata({
				title: d.type === 'episode' ? d.name : d.name,
				artist: d.type === 'episode' ? (d.seriesName ?? '') : (d.year ? String(d.year) : ''),
				artwork: art ? [{ src: new URL(art, location.origin).href, sizes: '512x768' }] : []
			});
			navigator.mediaSession.setActionHandler('play', () => video?.play());
			navigator.mediaSession.setActionHandler('pause', () => video?.pause());
			navigator.mediaSession.setActionHandler('seekbackward', () => seekBy(-10));
			navigator.mediaSession.setActionHandler('seekforward', () => seekBy(30));
		} catch {
			/* ei tuettu */
		}
	}

	async function acquireWakeLock(): Promise<void> {
		// 0.40.0: työpöytäsovellus (WebKitGTK ilman Screen Wake Lockia) estää näytönsäästäjän itse.
		if (!('wakeLock' in navigator)) {
			naytonEsto(true);
			return;
		}
		try {
			if (!wakeLock && 'wakeLock' in navigator && document.visibilityState === 'visible') {
				wakeLock = await navigator.wakeLock.request('screen');
				wakeLock.addEventListener('release', () => (wakeLock = null));
			}
		} catch {
			wakeLock = null;
		}
	}

	function releaseWakeLock(): void {
		if (!('wakeLock' in navigator)) naytonEsto(false);
		wakeLock?.release().catch(() => {});
		wakeLock = null;
	}

	$effect(() => {
		const itemId = id;
		untrack(() => begin(itemId));
	});

	// beta.42: tekstityksen nosto profiilin asetuksesta. Raidat ladataan vasta kun ne valitaan, joten rivit sovitetaan
	// myös raidan latautuessa ja jokaisen rivinvaihdon yhteydessä (`kiinnitaTekstitys`).
	let tekstitysKiinnitys: ReturnType<typeof kiinnitaTekstitys> | undefined;
	$effect(() => {
		if (!video) return;
		const k = kiinnitaTekstitys(video, () => soitin.lift);
		tekstitysKiinnitys = k;
		return () => {
			k.poista();
			tekstitysKiinnitys = undefined;
		};
	});
	$effect(() => {
		void soitin.lift;
		tekstitysKiinnitys?.paivita();
	});

	onMount(() => {
		try {
			const saved = JSON.parse(localStorage.getItem('media.aani') ?? 'null');
			if (saved && video) {
				video.volume = Math.min(1, Math.max(0, Number(saved.volume) || 1));
				video.muted = !!saved.muted;
			}
		} catch {
			/* oletukset */
		}
		// beta.38: etätoisto, jos selaimella on rajapinta (Chrome Android ja työpöytä, Safari; ei Firefox).
		if (video && 'remote' in video && video.remote) {
			remoteOn = true;
			watchRemote(video);
		}
		const progressTimer = setInterval(() => {
			if (video && !video.paused && reportedStart && !reportedStop) report('progress');
		}, 10_000);
		const onFs = () => (fullscreen = !!document.fullscreenElement);
		const onHide = () => reportStop();
		const onVisible = () => {
			if (document.visibilityState === 'visible' && video && !video.paused) acquireWakeLock();
		};
		window.addEventListener('keydown', onKey, { capture: true });
		window.addEventListener('deplex-media', mediaTapahtuma);
		document.addEventListener('fullscreenchange', onFs);
		window.addEventListener('pagehide', onHide);
		document.addEventListener('visibilitychange', onVisible);
		return () => {
			generation++;
			remoteDetach?.();
			clearInterval(progressTimer);
			clearTimeout(hideTimer);
			clearTimeout(kurkistusTimer);
			window.removeEventListener('keydown', onKey, { capture: true });
			window.removeEventListener('deplex-media', mediaTapahtuma);
			document.removeEventListener('fullscreenchange', onFs);
			window.removeEventListener('pagehide', onHide);
			document.removeEventListener('visibilitychange', onVisible);
			teardown();
			if ('mediaSession' in navigator) navigator.mediaSession.metadata = null;
		};
	});
</script>

<svelte:head>
	<title>{title ? `${title} – ${session.appName}` : session.appName}</title>
</svelte:head>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="player"
	class:idle={!chromeVisible}
	bind:this={shell}
	onmousemove={poke}
	ontouchstart={poke}
	data-keys="oma"
>
	<!-- svelte-ignore a11y_media_has_caption -->
	<video
		bind:this={video}
		playsinline
		preload="auto"
		poster={item ? sized(item.images.backdrop ?? item.images.still, 1280) : undefined}
		onpointerdown={onVideoPointerDown}
		onclick={onVideoClick}
		ondblclick={toggleFullscreen}
		onloadedmetadata={onLoadedMetadata}
		onplaying={onPlaying}
		onplay={() => (paused = false)}
		onpause={onPause}
		onwaiting={() => {
			waiting = true;
			stalls.waiting();
		}}
		oncanplay={() => {
			waiting = false;
			stalls.resumed();
		}}
		ontimeupdate={onTimeUpdate}
		ondurationchange={onDurationChange}
		onprogress={onProgress}
		onvolumechange={onVolumeChange}
		onended={onEnded}
		onerror={onVideoError}
	>
		{#each textSubs as s (s.index)}
			<track id={`t${s.index}`} kind="subtitles" src={siirretty(s.url)} srclang={s.language ?? 'und'} label={subLabel(s)} onload={() => tekstitysKiinnitys?.paivita()} />
		{/each}
	</video>

	{#if waiting && phase !== 'error' && !alku}
		<div class="spinner" role="status" aria-label={t.app.loading}></div>
	{/if}

	{#if alku && phase !== 'error'}
		<!-- beta.48: alkuteema ja tiedotekortti; Ohita näkyy koko ajan. -->
		<div class="alkuteema" data-alkuteema={alku.vaihe} data-alkuteema-id={alku.vaihe === 'video' ? alku.data.video?.id : alku.data.kortti?.id}>
			{#if alku.vaihe === 'video'}
				<!-- svelte-ignore a11y_media_has_caption -->
				<video bind:this={alkuVideo} playsinline preload="auto" onended={seuraavaAlku} onerror={seuraavaAlku}></video>
			{:else if alku.data.kortti}
				<div class="kortti" role="status">
					<p class="kortti-laji">{t.alkuteema.noticeLabel}</p>
					<h1 class="title-font">{alku.data.kortti.otsikko}</h1>
					{#if alku.data.kortti.teksti}<p class="kortti-teksti">{alku.data.kortti.teksti}</p>{/if}
					<div class="kortti-aika" style:--kesto={`${alku.data.kortti.kesto}s`} aria-hidden="true"><span></span></div>
				</div>
			{/if}
			<button type="button" class="ohita alku-ohita" bind:this={alkuOhita} data-alku-ohita onclick={seuraavaAlku}>
				{t.alkuteema.skip}<Icon name="next" size="1.1em" />
			</button>
		</div>
	{/if}

	{#if phase === 'upotettu'}
		<UpotettuSoitin
			bind:this={upotettu}
			tila={upotus}
			aaniNimet={upotusAaniNimet}
			tekstiNimet={upotusTekstiNimet}
			otsikko={title}
			alaotsikko={subtitleLine ?? ''}
			onlopeta={lopetaUpotettu}
			edellinen={previous ? { nimi: previous.name, avaa: goPrevious } : null}
			seuraava={next ? { nimi: next.name, avaa: () => goNext() } : null}
			luvut={luvut.map((l) => l.alku)}
			toistotapa={pb && session.me?.account.isAdmin ? pb : null}
			onaani={muistaUpotettuAani}
		/>
	{/if}

	{#if phase === 'valinta'}
		<div class="failure valinta" role="dialog" aria-labelledby="soitin-valinta" data-soitin-valinta>
			<h1 id="soitin-valinta" class="title-font">{t.player.valintaOtsikko}</h1>
			<div class="valinnat">
				<button class="btn primary" type="button" onclick={() => valitseSoitin('mpv')} data-autofocus data-valitse-soitin="mpv">
					<strong>{t.player.valintaMpv}</strong><small>{t.player.valintaMpvOhje}</small>
				</button>
				<button class="btn" type="button" onclick={() => valitseSoitin('selain')} data-valitse-soitin="selain">
					<strong>{t.player.valintaSelain}</strong><small>{t.player.valintaSelainOhje}</small>
				</button>
			</div>
			<p class="muted">{t.player.valintaMuisto}</p>
			<button class="btn quiet" type="button" onclick={exit}>{t.player.back}</button>
		</div>
	{/if}

	{#if phase === 'mpv'}
		<div class="failure mpv" role="status" data-mpv>
			<h1 class="title-font">{t.player.mpvPlaying}</h1>
			<p>{title}{subtitleLine ? ` – ${subtitleLine}` : ''}</p>
			<p class="muted">{t.player.mpvHint}</p>
			<div class="row">
				<button class="btn primary" type="button" onclick={lopetaMpvToisto} data-autofocus>{t.player.mpvStop}</button>
				<button class="btn" type="button" onclick={toistaSelaimessa} data-mpv-selain>{t.player.mpvInBrowser}</button>
			</div>
		</div>
	{/if}

	{#if phase === 'error'}
		<div class="failure" role="alert">
			<h1 class="title-font">{t.player.failed}</h1>
			<p class="muted">{failure}</p>
			<div class="row">
				<button class="btn primary" type="button" onclick={retry} data-autofocus>{t.player.retry}</button>
				<button class="btn" type="button" onclick={exit}>{t.player.back}</button>
				<button class="btn quiet" type="button" onclick={reportBug}><Icon name="bug" />{t.bug.button}</button>
			</div>
			{#if failure === t.player.upotusFailed}
				<button class="btn quiet" type="button" onclick={upotettuSelaimeen} data-upotettu-selaimeen>{t.player.upotusSelain}</button>
			{/if}
		</div>
	{/if}

	{#if (aaniIlmoitus || mykistysVihje) && phase !== 'error'}
		<div class="ilmoitukset">
			{#if mykistysVihje}
				<div class="aani-ilmoitus" role="status" data-mykistys-vihje={mykistysVihje}>
					<Icon name="volumeMute" size="1.2em" />
					<p>{mykistysVihje === 'muted' ? t.player.mutedHint : t.player.lowVolumeHint}</p>
					<button type="button" class="btn" data-palauta-aani onclick={palautaAani}>{t.player.unmuteNow}</button>
					<button type="button" class="icon" aria-label={t.player.audioNoticeClose} onclick={() => (mykistysVihje = null)}><Icon name="close" size="1.1em" /></button>
				</div>
			{/if}
			{#if aaniIlmoitus}
				<div class="aani-ilmoitus" role="status" data-aani-ilmoitus>
					<p>{aaniIlmoitusTeksti(aaniIlmoitus)}</p>
					{#if tekstitysPuuttuu && subTila?.canAdd}
						<button type="button" class="btn" data-hae-tekstitys onclick={haeTekstitysIlmoituksesta}>{t.player.audioNoticeSearch(t.item.languages[tekstitysKieli]?.toLowerCase() ?? tekstitysKieli)}</button>
					{/if}
					<button type="button" class="icon" aria-label={t.player.audioNoticeClose} onclick={() => (aaniIlmoitus = null)}><Icon name="close" size="1.1em" /></button>
				</div>
			{/if}
		</div>
	{/if}
	{#if ohitaNappi}
		<button type="button" class="ohita" class:nostettu={chromeVisible} data-ohita={ohitaNappi.kind} onclick={() => ohitaNappi && ohitaSegmentti(ohitaNappi)}>
			{ohitusTeksti(ohitaNappi.kind)}<Icon name="next" size="1.1em" />
		</button>
	{/if}
	{#if peruttava}
		<div class="ohitettu" role="status" data-ohitettu={peruttava.kind}>
			<p>{peruttava.kind === 'mainos' ? t.player.skipped : t.player.skippedIntro}</p>
			<button type="button" class="btn" data-peru-ohitus onclick={peruOhitus}>{t.player.undo}</button>
		</div>
	{/if}
	<div class="chrome" class:shown={chromeVisible}>
		<div class="top">
			<button class="icon" type="button" onclick={exit} aria-label={t.player.back}><Icon name="back" size="1.5em" /></button>
			{#if katkolta}
				<!-- beta.62–63: avattu mainoskatkon ajaksi suorasta lähetyksestä (omaan välilehteensä). -->
				<button class="btn" class:primary={ohjelmaJatkuu} type="button" onclick={takaisinLahetykseen} data-katko-takaisin>
					<Icon name="tv" />{ohjelmaJatkuu ? t.katko.jatkuuPalaa : t.katko.takaisinLahetykseen}
				</button>
			{/if}
			<div class="titles">
				<p class="title">{title}</p>
				{#if subtitleLine}<p class="sub">{subtitleLine}</p>{/if}
			</div>
			{#if remoteState !== 'disconnected'}
				<p class="method" data-remote-state={remoteState}>
					<Icon name="cast" size="1em" />{remoteState === 'connected' ? t.cast.remoteOn : t.cast.starting}{subIndex >= 0 && burned === null ? ` · ${t.cast.remoteNoSubs}` : ''}
				</p>
			{/if}
			{#if pb && (kuvailu || pb.onlyDescriptive)}
				<p class="method" data-kuvailu title={pb.onlyDescriptive ? t.player.onlyDescriptiveHint : ''}>
					<Icon name="audio" size="1em" />{pb.onlyDescriptive ? t.player.onlyDescriptive : t.player.audioDescriptive}
				</p>
			{/if}
			{#if pb && session.me?.account.isAdmin}
				<p class="method">
					<Toistotapa tapa={pb.playMethod} syyt={pb.transcodeReasons} laatu={pb.quality} />
				</p>
			{/if}
			{#if item}
				<span class="cast" class:right={!(pb && session.me?.account.isAdmin)}>
					<CastButton body={castBody} onbefore={handOver} onstarted={exit} remote={remoteOn ? remoteCast : undefined} />
				</span>
			{/if}
		</div>

		<div class="bottom" bind:this={controlsEl}>
			<div class="timeline" bind:clientWidth={aikajanaLeveys}>
				{#if kurkistus && duration > 0}
					<AikajanaKurkistus tiedot={esikatselu} aika={kurkistus.aika} osuus={kurkistus.osuus} leveys={aikajanaLeveys} />
				{/if}
				{#if duration > 0 && segmentit.length}
					<div class="segmentit" aria-hidden="true">
						{#each segmentit as s (s.start)}
							<span class={`seg-${s.kind}`} style:left={`${(s.start / duration) * 100}%`} style:width={`${(Math.max(0, Math.min(s.end, duration) - s.start) / duration) * 100}%`}></span>
						{/each}
					</div>
				{/if}
				{#if duration > 0 && luvut.length > 1}
					<div class="luvut" aria-hidden="true" data-luvut>
						{#each luvut.slice(1) as l (l.alku)}
							<span style:left={`${(l.alku / duration) * 100}%`}></span>
						{/each}
					</div>
				{/if}
				<input
					class="seek"
					type="range"
					min="0"
					max={Math.max(1, Math.floor(duration))}
					step="1"
					value={Math.floor(shownTime)}
					disabled={phase !== 'ready'}
					style:--p={duration ? shownTime / duration : 0}
					style:--b={duration ? Math.min(1, bufferedEnd / duration) : 0}
					aria-label={t.player.seek}
					aria-valuetext={`${clock(shownTime)} / ${clock(duration)}`}
					oninput={(e) => {
						scrub = Number(e.currentTarget.value);
						kelattuNostolla = null;
						poke();
						// Sormen veto ja nuolinäppäimet aikajanalla: kohta näkyy vedon ajan.
						clearTimeout(kurkistusTimer);
						kurkistus = { aika: scrub, osuus: duration ? Math.min(1, scrub / duration) : 0 };
					}}
					onchange={(e) => {
						const kohta = Number(e.currentTarget.value);
						scrub = null;
						// Nosto (alla) kelasi jo tähän kohtaan: ei kelata toista kertaa.
						if (kelattuNostolla === kohta) {
							kelattuNostolla = null;
							return;
						}
						kelattuNostolla = null;
						seekTo(kohta);
						kurkistaHetkeksi(kohta, 700);
					}}
					onpointermove={kurkistaKohdasta}
					onpointerenter={kurkistaKohdasta}
					onpointerup={() => {
						// beta.69 (vikailmoitus 7bbd2bf7): Chrome antaa pointerupin ennen change-tapahtumaa. Kun scrub
						// nollattiin tässä, Svelte palautti liukusäätimen arvon vanhaan kohtaan ennen kuin selain ehti
						// verrata arvoja, eikä change-tapahtumaa tullut: klikkaus tai veto aikajanalla ei kelannut.
						// Nyt nosto kelaa itse. Veto, joka päättyy samaan kohtaan, ei kelaa eikä jätä kurkistusta ruutuun.
						if (scrub === null) return;
						const kohta = scrub;
						scrub = null;
						if (Math.abs(kohta - (video?.currentTime ?? 0)) < 1) {
							lopetaKurkistus();
							return;
						}
						kelattuNostolla = kohta;
						seekTo(kohta);
						kurkistaHetkeksi(kohta, 700);
					}}
					onpointercancel={() => {
						scrub = null;
						lopetaKurkistus();
					}}
					onpointerleave={(e) => {
						// Kosketuksella leave tulee heti noston jälkeen: annetaan jälkikurkistuksen (700 ms) näkyä.
						if (scrub === null && e.pointerType !== 'touch') lopetaKurkistus();
					}}
				/>
				<p class="times">
					<span>{clock(shownTime)}</span>
					<span>{duration ? `−${clock(Math.max(0, duration - shownTime))}` : ''}</span>
				</p>
			</div>
			<div class="buttons">
				<button class="icon" type="button" onclick={() => seekBy(-10)} aria-label={t.player.rewind} disabled={phase !== 'ready'}>
					<Icon name="rewind" size="1.6em" />
				</button>
				<button
					class="icon big"
					type="button"
					bind:this={playButton}
					onclick={toggle}
					aria-label={paused ? t.player.play : t.player.pause}
					disabled={phase !== 'ready'}
				>
					<Icon name={paused ? 'play' : 'pause'} size="1.7em" />
				</button>
				<button class="icon" type="button" onclick={() => seekBy(30)} aria-label={t.player.forward} disabled={phase !== 'ready'}>
					<Icon name="forward" size="1.6em" />
				</button>
				{#if luvut.length > 1}
					<button class="icon tipped" type="button" onclick={edellinenLuku} aria-label={t.player.prevChapter} data-tip={t.player.prevChapter} disabled={phase !== 'ready'} data-edellinen-luku>
						<Icon name="chapterPrev" size="1.4em" />
					</button>
					<button class="icon tipped" type="button" onclick={seuraavaLuku} aria-label={t.player.nextChapter} data-tip={t.player.nextChapter} disabled={phase !== 'ready' || nykyinenKohtaus + 1 >= luvut.length} data-seuraava-luku>
						<Icon name="chapterNext" size="1.4em" />
					</button>
				{/if}
				<div class="volume">
					<button class="icon" type="button" onclick={toggleMute} aria-label={muted ? t.player.unmute : t.player.mute}>
						<Icon name={muted || volume === 0 ? 'volumeMute' : 'volume'} size="1.5em" />
					</button>
					<input
						class="vol"
						type="range"
						min="0"
						max="1"
						step="0.05"
						value={muted ? 0 : volume}
						style:--p={muted ? 0 : volume}
						aria-label={t.player.volume}
						oninput={(e) => setVolume(Number(e.currentTarget.value))}
					/>
				</div>
				<span class="spacer"></span>
				<button class="icon tipped" type="button" onclick={reportBug} aria-label={t.bug.button} data-tip={t.bug.button}>
					<Icon name="bug" size="1.45em" />
				</button>
				{#if pb && kohtaukset}
					<button
						class="icon"
						type="button"
						data-menu="kohtaukset"
						aria-haspopup="menu"
						aria-expanded={menu === 'kohtaukset'}
						aria-label={t.player.scenes}
						onclick={() => openMenu('kohtaukset')}
					>
						<Icon name="kohtaukset" size="1.5em" />
					</button>
				{/if}
				{#if pb && (pb.subtitles.length || subTila?.canAdd)}
					<button
						class="icon"
						type="button"
						data-menu="subs"
						class:on={subIndex >= 0}
						aria-haspopup="menu"
						aria-expanded={menu === 'subs'}
						aria-label={t.player.subtitles}
						onclick={() => openMenu('subs')}
					>
						<Icon name="subtitles" size="1.5em" />
					</button>
				{/if}
				{#if pb && pb.audioTracks.length > 1}
					<button
						class="icon"
						type="button"
						data-menu="audio"
						aria-haspopup="menu"
						aria-expanded={menu === 'audio'}
						aria-label={t.player.audio}
						onclick={() => openMenu('audio')}
					>
						<Icon name="audio" size="1.5em" />
					</button>
				{/if}
				{#if pb && pb.quality}
					<button
						class="icon quality-btn"
						type="button"
						data-menu="quality"
						aria-haspopup="menu"
						aria-expanded={menu === 'quality'}
						aria-label={`${t.player.quality}: ${pb.quality.applied === 'original' ? t.player.qualityOriginal : pb.quality.applied}`}
						onclick={() => openMenu('quality')}
					>
						<span class="quality-mark" aria-hidden="true">{pb.quality.applied === 'original' ? 'HD' : pb.quality.applied.replace('p', '')}</span>
					</button>
				{/if}
				{#if previous}
					<button class="icon tipped" type="button" onclick={goPrevious} aria-label={`${t.player.prevEpisode}: ${previous.name}`} data-tip={t.player.prevEpisode} data-edellinen-jakso>
						<Icon name="previous" size="1.4em" />
					</button>
				{/if}
				{#if next}
					<button class="icon tipped" type="button" onclick={() => goNext()} aria-label={`${t.player.watchNow}: ${next.name}`} data-tip={t.player.nextEpisode} data-seuraava-jakso>
						<Icon name="next" size="1.4em" />
					</button>
				{/if}
				<button class="icon" type="button" onclick={toggleFullscreen} aria-label={fullscreen ? t.player.exitFullscreen : t.player.fullscreen}>
					<Icon name={fullscreen ? 'fullscreenExit' : 'fullscreen'} size="1.5em" />
				</button>
			</div>
		</div>
	</div>

	{#if menu && pb}
		{@const otsikko = menu === 'subs' ? t.player.subtitles : menu === 'quality' ? t.player.quality : menu === 'kohtaukset' ? t.player.scenes : t.player.audio}
		<div class="menu" class:kohtausvalikko={menu === 'kohtaukset'} role="menu" aria-label={otsikko} bind:this={menuEl} data-valikko={menu}>
			<p class="menu-title">{otsikko}</p>
			{#if menu === 'kohtaukset' && kohtaukset}
				{#if kohtaukset.laji === 'automaattinen'}<p class="menu-note">{t.player.scenesAuto}</p>{/if}
				{#each kohtaukset.kohtaukset as k, i (k.alku)}
					<button
						type="button"
						class="kohtaus"
						role="menuitemradio"
						aria-checked={i === nykyinenKohtaus}
						onclick={() => valitseKohtaus(k)}
						data-kohtaus={k.alku}
					>
						<KohtausKuva tiedot={esikatselu} aika={k.alku} leveys={112} />
						<span class="kohtaus-teksti">
							<span class="kohtaus-nimi">{kohtauksenNimi(k, i)}</span>
							<span class="kohtaus-aika">{clock(k.alku)}</span>
						</span>
					</button>
				{/each}
			{:else if menu === 'quality'}
				{#each QUALITIES as q (q)}
					<button type="button" role="menuitemradio" aria-checked={(quality ?? pb.quality?.setting) === q} onclick={() => chooseQuality(q)}>
						<span class="mark">{#if (quality ?? pb.quality?.setting) === q}<Icon name="check" />{/if}</span>{qualityLabel(q)}
					</button>
				{/each}
				{#if pb.quality?.remote}<p class="menu-note">{t.player.qualityRemoteNote}</p>{/if}
			{:else if menu === 'subs'}
				<button type="button" role="menuitemradio" aria-checked={subIndex < 0} onclick={() => chooseSubtitle(-1)}>
					<span class="mark">{#if subIndex < 0}<Icon name="check" />{/if}</span>{t.player.noSubtitles}
				</button>
				{#each pb.subtitles as s (s.index)}
					<button type="button" role="menuitemradio" aria-checked={subIndex === s.index} onclick={() => chooseSubtitle(s.index)}>
						<span class="mark">{#if subIndex === s.index}<Icon name="check" />{/if}</span>{subLabel(s)}
					</button>
				{/each}
				{#if subTila?.canAdd}
					<button type="button" role="menuitem" data-testid="tekstitys-valikko" onclick={openSubSearch}>
						<span class="mark"></span>{t.tekstitys.menuMore}
					</button>
				{/if}
				{#if siirrettavissa}
					<div class="ajoitus" role="group" aria-label={t.player.subtitleTiming} data-tekstisiirto={tekstiSiirto}>
						<p class="menu-title">{t.player.subtitleTiming}</p>
						<div class="ajoitus-rivi">
							<button type="button" onclick={() => asetaSiirto(tekstiSiirto - SIIRTO_ASKEL)} disabled={tekstiSiirto <= -SIIRTO_RAJA} aria-label={`${t.player.subtitleEarlier} (−0,25 s)`} title={t.player.subtitleEarlier} data-siirto="aiemmin">−</button>
							<output aria-live="polite">{siirtoTeksti}</output>
							<button type="button" onclick={() => asetaSiirto(tekstiSiirto + SIIRTO_ASKEL)} disabled={tekstiSiirto >= SIIRTO_RAJA} aria-label={`${t.player.subtitleLater} (+0,25 s)`} title={t.player.subtitleLater} data-siirto="myohemmin">+</button>
							<button type="button" class="ajoitus-nollaa" onclick={() => asetaSiirto(0)} disabled={tekstiSiirto === 0} data-siirto="nollaa">{t.player.subtitleTimingReset}</button>
						</div>
						<p class="menu-note">{t.player.subtitleTimingNote}</p>
					</div>
				{/if}
			{:else}
				{#each pb.audioTracks as a (a.index)}
					<button type="button" role="menuitemradio" aria-checked={audioIndex === a.index} onclick={() => chooseAudio(a.index)}>
						<span class="mark">{#if audioIndex === a.index}<Icon name="check" />{/if}</span>{audioLabel(a)}
					</button>
				{/each}
			{/if}
		</div>
	{/if}

	{#if showNext && next}
		<div class="next" role="status">
			<p class="next-in">{t.player.nextIn(Math.ceil(remainingSec))}</p>
			<p class="next-name">
				{episodeCode(next.seasonNumber, next.indexNumber)}
				{next.name}
			</p>
			<div class="row">
				<button class="btn primary" type="button" onclick={() => goNext()}><Icon name="play" />{t.player.watchNow}</button>
				<button class="btn quiet" type="button" onclick={() => (nextDismissed = true)}>{t.player.cancel}</button>
			</div>
		</div>
	{/if}

	{#if arvioKysely}
		<div class="arvio-kysely" role="dialog" aria-labelledby="arvio-kysymys" data-arvio-kysely>
			<p id="arvio-kysymys"><strong>{arvioKiitos ? t.arvio.kiitos : t.arvio.kysymys}</strong><span>{arvioKysely.nimi}</span></p>
			{#if !arvioKiitos}
				<Arviointi itemId={arvioKysely.itemId} bind:arvo={arvioArvo} onValittu={arvioitu} />
				<button class="btn quiet pieni" type="button" onclick={suljeArvio} data-arvio-ei-nyt>{t.arvio.eiNyt}</button>
			{/if}
		</div>
	{/if}
	{#if ending && next}
		{@const pic = next.images.still ?? next.images.thumb ?? next.images.backdrop}
		<div class="ending" role="dialog" aria-modal="true" aria-labelledby="ending-title" data-ending={ending}>
			<div class="ending-card">
				{#if pic}
					<img class="ending-img" src={sized(pic, 560)} alt="" />
				{/if}
				<div class="ending-text">
					<p class="ending-kicker" id="ending-title">{ending === 'ask' ? t.player.stillWatching : t.player.upNext}</p>
					<p class="ending-name">{[episodeCode(next.seasonNumber, next.indexNumber), next.name].filter(Boolean).join(' ')}</p>
					{#if next.overview}<p class="ending-overview">{next.overview}</p>{/if}
					{#if ending === 'countdown'}
						<p class="ending-in" aria-live="polite" data-countdown={countdown}>{t.player.startsIn(countdown)}</p>
					{/if}
					<div class="row">
						<button bind:this={continueButton} class="btn primary" type="button" onclick={() => goNext()} data-ending-action="jatka">
							<Icon name="play" />{ending === 'ask' ? t.player.keepWatching : ending === 'manual' ? t.player.watchNow : t.player.continueNow}
						</button>
						<button bind:this={menuButton} class="btn quiet" type="button" onclick={backToMenu} data-ending-action="paluu">
							{t.player.backToMenu}
						</button>
					</div>
				</div>
			</div>
		</div>
	{/if}
</div>

<style>
	.player {
		position: fixed;
		inset: 0;
		z-index: 50;
		background: #000;
		color: #f4f6f8;
		overflow: hidden;
	}

	.player.idle {
		cursor: none;
	}

	video {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: contain;
		background: #000;
	}

	/* Ohjaimet: tummat liukumat ylä- ja alareunassa, muuten kuva saa tilan. */
	.chrome {
		position: absolute;
		inset: 0;
		display: grid;
		grid-template-rows: auto 1fr auto;
		/* beta.49: sarake on ruudun levyinen. Ilman tätä ohjainrivin vähimmäisleveys venytti aikajanan kapealla
		   puhelimella ruudun yli (390 px: aikajana 413 px, loppuaika ja koko näyttö -painike piilossa). */
		grid-template-columns: minmax(0, 1fr);
		pointer-events: none;
		opacity: 0;
		transition: opacity 0.3s var(--ease);
	}

	.chrome.shown {
		opacity: 1;
	}

	.chrome.shown .top,
	.chrome.shown .bottom {
		pointer-events: auto;
	}

	.top {
		grid-row: 1;
		display: flex;
		align-items: center;
		gap: 1rem;
		padding: 1.2rem var(--gutter) 3.5rem;
		background: linear-gradient(180deg, rgb(0 0 0 / 0.72), transparent);
	}

	.titles {
		min-width: 0;
	}

	.title {
		font-family: var(--font-title);
		font-size: var(--fs-xl);
		font-weight: 520;
		line-height: 1.15;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.sub {
		color: rgb(255 255 255 / 0.75);
	}

	.cast.right {
		margin-left: auto;
	}

	.cast :global(.icon) {
		color: #f4f6f8;
	}

	.ilmoitukset {
		position: absolute;
		z-index: 5;
		top: 4.5rem;
		left: 50%;
		transform: translateX(-50%);
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.5rem;
		width: min(46rem, calc(100% - 2rem));
	}

	.aani-ilmoitus {
		display: flex;
		align-items: center;
		gap: 0.8rem;
		max-width: 100%;
		padding: 0.7rem 0.8rem 0.7rem 1.1rem;
		border-radius: var(--radius, 12px);
		background: rgb(20 20 20 / 0.88);
		border: 1px solid rgb(255 255 255 / 0.18);
		color: #fff;
		font-size: var(--fs-s);
	}

	.aani-ilmoitus p {
		margin: 0;
	}

	.method {
		margin-left: auto;
		font-size: var(--fs-xs);
		color: rgb(255 255 255 / 0.7);
		border: 1px solid rgb(255 255 255 / 0.25);
		border-radius: 999px;
		padding: 0.2rem 0.7rem;
		white-space: nowrap;
	}

	.bottom {
		grid-row: 3;
		padding: 4rem var(--gutter) 1.4rem;
		background: linear-gradient(0deg, rgb(0 0 0 / 0.8), transparent);
	}

	.timeline {
		position: relative;
		display: grid;
		gap: 0.35rem;
	}

	/* beta.46: segmentit aikajanan yläpuolella (mainokset himmeinä, alkutunnukset ohuina). */
	.segmentit {
		position: relative;
		height: 4px;
		margin-bottom: -2px;
		pointer-events: none;
	}
	.segmentit span {
		position: absolute;
		top: 0;
		height: 100%;
		border-radius: 2px;
		background: rgb(255 255 255 / 0.45);
	}
	.luvut {
		position: relative;
		height: 0;
		pointer-events: none;
	}
	.luvut span {
		position: absolute;
		top: 0.55rem;
		width: 3px;
		height: 8px;
		margin-left: -1px;
		border-radius: 1px;
		background: rgb(255 255 255 / 0.85);
		box-shadow: 0 0 0 1px rgb(0 0 0 / 0.35);
		z-index: 2;
	}
	.segmentit .seg-mainos {
		background: color-mix(in oklab, var(--sun) 70%, transparent);
	}

	.ohita {
		position: absolute;
		z-index: 6;
		right: var(--gutter, 2rem);
		bottom: 2.5rem;
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.75rem 1.2rem;
		border-radius: 999px;
		border: 1px solid rgb(255 255 255 / 0.6);
		background: rgb(15 15 15 / 0.82);
		color: #fff;
		font: inherit;
		font-weight: 600;
		cursor: pointer;
		transition: bottom 0.2s var(--ease);
	}
	.ohita.nostettu {
		bottom: 9.5rem;
	}

	/* beta.48: alkuteema peittää pääkohteen, kunnes se loppuu tai ohitetaan. */
	.alkuteema {
		position: absolute;
		inset: 0;
		z-index: 8;
		background: #000;
		display: grid;
		place-items: center;
	}
	.alkuteema video {
		width: 100%;
		height: 100%;
		object-fit: contain;
		background: #000;
	}
	.alku-ohita {
		z-index: 9;
		bottom: 2.5rem;
	}
	.kortti {
		max-width: min(46rem, 88vw);
		padding: 2.4rem 2.6rem 2rem;
		border-radius: 18px;
		background: linear-gradient(180deg, rgb(20 32 54 / 0.96), rgb(10 16 28 / 0.96));
		border: 1px solid rgb(224 188 104 / 0.35);
		box-shadow: 0 30px 80px -30px rgb(0 0 0 / 0.8);
		text-align: center;
		display: grid;
		gap: 0.9rem;
	}
	.kortti-laji {
		margin: 0;
		color: #e0bc68;
		font-size: var(--fs-s);
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}
	.kortti h1 {
		margin: 0;
		font-size: clamp(1.8rem, 1.2rem + 2.4vw, 3.2rem);
		line-height: 1.15;
	}
	.kortti-teksti {
		margin: 0;
		font-size: var(--fs-l);
		color: #d6dde6;
		white-space: pre-line;
	}
	.kortti-aika {
		height: 3px;
		border-radius: 2px;
		background: rgb(255 255 255 / 0.15);
		overflow: hidden;
		margin-top: 0.6rem;
	}
	.kortti-aika span {
		display: block;
		height: 100%;
		background: #e0bc68;
		transform-origin: left;
		animation: kortti-aika var(--kesto) linear forwards;
	}
	@keyframes kortti-aika {
		from {
			transform: scaleX(0);
		}
		to {
			transform: scaleX(1);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.kortti-aika span {
			animation: none;
			transform: scaleX(1);
		}
	}
	.ohita:hover,
	.ohita:focus-visible {
		background: #fff;
		color: #111;
		outline: none;
	}

	.ohitettu {
		position: absolute;
		z-index: 6;
		right: var(--gutter, 2rem);
		bottom: 9.5rem;
		display: flex;
		align-items: center;
		gap: 0.8rem;
		padding: 0.6rem 0.7rem 0.6rem 1.1rem;
		border-radius: var(--radius, 12px);
		background: rgb(20 20 20 / 0.88);
		border: 1px solid rgb(255 255 255 / 0.18);
		color: #fff;
	}
	.ohitettu p {
		margin: 0;
	}

	.times {
		display: flex;
		justify-content: space-between;
		font-variant-numeric: tabular-nums;
		font-size: var(--fs-s);
		color: rgb(255 255 255 / 0.8);
	}

	/* Aikajana on horisonttiviiva: kulta katsottu, himmeä puskuroitu. */
	input[type='range'] {
		-webkit-appearance: none;
		appearance: none;
		width: 100%;
		height: 1.6rem;
		background: transparent;
		cursor: pointer;
		margin: 0;
	}

	input[type='range']:focus-visible {
		outline: none;
	}

	input[type='range']::-webkit-slider-runnable-track {
		height: 4px;
		border-radius: 2px;
		background: linear-gradient(
			90deg,
			var(--sun) calc(var(--p) * 100%),
			rgb(255 255 255 / 0.42) calc(var(--p) * 100%),
			rgb(255 255 255 / 0.42) calc(var(--b, 0) * 100%),
			rgb(255 255 255 / 0.18) calc(var(--b, 0) * 100%)
		);
	}

	input[type='range']::-moz-range-track {
		height: 4px;
		border-radius: 2px;
		background: linear-gradient(
			90deg,
			var(--sun) calc(var(--p) * 100%),
			rgb(255 255 255 / 0.42) calc(var(--p) * 100%),
			rgb(255 255 255 / 0.42) calc(var(--b, 0) * 100%),
			rgb(255 255 255 / 0.18) calc(var(--b, 0) * 100%)
		);
	}

	input[type='range']::-webkit-slider-thumb {
		-webkit-appearance: none;
		width: 14px;
		height: 14px;
		margin-top: -5px;
		border-radius: 50%;
		background: var(--sun);
		border: 0;
		box-shadow: 0 0 0 0 var(--sun-soft);
		transition: transform 0.12s var(--ease), box-shadow 0.12s var(--ease);
	}

	input[type='range']::-moz-range-thumb {
		width: 14px;
		height: 14px;
		border-radius: 50%;
		background: var(--sun);
		border: 0;
	}

	input[type='range']:hover::-webkit-slider-thumb,
	input[type='range']:focus-visible::-webkit-slider-thumb {
		transform: scale(1.35);
		box-shadow: 0 0 0 6px var(--sun-soft);
	}

	input[type='range']:focus-visible::-moz-range-thumb {
		box-shadow: 0 0 0 6px var(--sun-soft);
	}

	.buttons {
		display: flex;
		align-items: center;
		gap: 0.3rem;
		margin-top: 0.3rem;
	}

	.spacer {
		flex: 1;
	}

	.icon {
		display: grid;
		place-items: center;
		width: 3rem;
		height: 3rem;
		border: 0;
		border-radius: 50%;
		background: transparent;
		color: inherit;
		cursor: pointer;
		flex: none;
	}

	.icon.big {
		width: 3.6rem;
		height: 3.6rem;
	}

	.icon:hover {
		background: rgb(255 255 255 / 0.12);
	}

	.icon:focus-visible {
		outline: var(--focus);
		outline-offset: 1px;
		border-radius: 50%;
	}

	.icon:disabled {
		opacity: 0.4;
		cursor: default;
	}

	.icon.on {
		color: var(--sun);
	}

	/* Vikailmoituksen painike: nimi näkyy heti, kun hiiri tai valinta on painikkeen päällä. */
	.icon.tipped {
		position: relative;
	}

	.icon.tipped::after {
		content: attr(data-tip);
		position: absolute;
		bottom: calc(100% + 0.45rem);
		left: 50%;
		transform: translate(-50%, 4px);
		padding: 0.35rem 0.65rem;
		border-radius: 6px;
		background: rgb(16 20 26 / 0.94);
		box-shadow: 0 2px 10px rgb(0 0 0 / 0.4);
		color: #f4f6f8;
		font-size: 0.85rem;
		font-weight: 550;
		white-space: nowrap;
		pointer-events: none;
		opacity: 0;
		transition:
			opacity 0.15s var(--ease),
			transform 0.15s var(--ease);
	}

	.icon.tipped:hover::after,
	.icon.tipped:focus-visible::after {
		opacity: 1;
		transform: translate(-50%, 0);
	}

	.volume {
		display: flex;
		align-items: center;
		margin-left: 0.4rem;
	}

	.vol {
		width: 6.5rem;
	}

	.vol::-webkit-slider-runnable-track {
		background: linear-gradient(90deg, #f4f6f8 calc(var(--p) * 100%), rgb(255 255 255 / 0.25) calc(var(--p) * 100%)) !important;
	}

	.vol::-moz-range-track {
		background: linear-gradient(90deg, #f4f6f8 calc(var(--p) * 100%), rgb(255 255 255 / 0.25) calc(var(--p) * 100%)) !important;
	}

	.menu {
		position: absolute;
		right: var(--gutter);
		bottom: 7.4rem;
		z-index: 3;
		min-width: 17rem;
		max-height: 55vh;
		overflow-y: auto;
		display: grid;
		padding: 0.4rem;
		border-radius: 12px;
		background: rgb(13 22 40 / 0.94);
		border: 1px solid rgb(255 255 255 / 0.14);
		backdrop-filter: blur(10px);
		box-shadow: var(--shadow);
	}

	.menu-title {
		padding: 0.55rem 0.8rem 0.4rem;
		font-size: var(--fs-s);
		color: rgb(255 255 255 / 0.65);
	}

	.menu-note {
		max-width: 17rem;
		padding: 0.35rem 0.8rem 0.6rem;
		font-size: var(--fs-s);
		line-height: 1.35;
		color: rgb(255 255 255 / 0.6);
	}

	.quality-mark {
		display: inline-grid;
		place-items: center;
		min-width: 2.1em;
		padding: 0.12em 0.3em;
		border: 1.5px solid currentColor;
		border-radius: 0.3em;
		font-size: 0.78em;
		font-weight: 700;
		letter-spacing: 0.02em;
		line-height: 1.1;
	}

	.menu button {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.65rem 0.8rem;
		border: 0;
		border-radius: 8px;
		background: transparent;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}

	.menu button:hover {
		background: rgb(255 255 255 / 0.1);
	}

	.menu button[aria-checked='true'] {
		color: var(--sun);
	}

	/* 1.6: tekstityksen ajoitus. */
	.ajoitus {
		display: grid;
		margin-top: 0.3rem;
		border-top: 1px solid rgb(255 255 255 / 0.14);
	}

	.ajoitus-rivi {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0 0.4rem 0.2rem;
	}

	.ajoitus-rivi button {
		justify-content: center;
		min-width: 2.8rem;
		min-height: 2.8rem;
		padding: 0.4rem 0.7rem;
		border: 1px solid rgb(255 255 255 / 0.2);
		font-size: var(--fs-l);
	}

	.ajoitus-rivi button.ajoitus-nollaa {
		margin-left: auto;
		font-size: inherit;
	}

	.ajoitus-rivi button:disabled {
		opacity: 0.4;
		cursor: default;
	}

	.ajoitus-rivi output {
		min-width: 5.2rem;
		text-align: center;
		font-variant-numeric: tabular-nums;
	}

	/* 1.5: kohtaukset kuvineen (kuva aikajanan esikatselukuvista). */
	.menu.kohtausvalikko {
		width: min(24rem, calc(100vw - 2 * var(--gutter)));
		max-height: min(70vh, 36rem);
	}

	.menu button.kohtaus {
		gap: 0.8rem;
		padding: 0.45rem 0.6rem;
	}

	.menu button.kohtaus[aria-checked='true'] {
		background: rgb(255 255 255 / 0.08);
	}

	.kohtaus-teksti {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.kohtaus-nimi {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.kohtaus-aika {
		font-size: var(--fs-s);
		font-variant-numeric: tabular-nums;
		color: rgb(255 255 255 / 0.6);
	}

	.mark {
		width: 1.3em;
		display: inline-grid;
	}

	.spinner {
		position: absolute;
		left: 50%;
		top: 50%;
		width: 3.2rem;
		height: 3.2rem;
		margin: -1.6rem 0 0 -1.6rem;
		border-radius: 50%;
		border: 3px solid rgb(255 255 255 / 0.18);
		border-top-color: var(--sun);
		animation: kierto 0.9s linear infinite;
		pointer-events: none;
	}

	@keyframes kierto {
		to {
			transform: rotate(360deg);
		}
	}

	.failure {
		position: absolute;
		inset: 0;
		z-index: 2;
		display: grid;
		place-content: center;
		justify-items: center;
		gap: 1rem;
		padding: 2rem var(--gutter);
		text-align: center;
		background: rgb(0 0 0 / 0.75);
	}

	.failure h1 {
		font-size: var(--fs-2xl);
	}

	/* 0.34.0: soittimen valinta ensimmäisellä toistolla. */
	.valinnat {
		display: grid;
		gap: 0.7rem;
		width: min(28rem, 100%);
	}

	.valinnat .btn {
		display: grid;
		gap: 0.2rem;
		justify-items: start;
		padding: 0.9rem 1.1rem;
		text-align: left;
		white-space: normal;
	}

	.valinnat small {
		font-weight: 400;
		opacity: 0.85;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.7rem;
		justify-content: center;
	}

	.next {
		position: absolute;
		right: var(--gutter);
		bottom: 8rem;
		z-index: 2;
		display: grid;
		gap: 0.5rem;
		max-width: 24rem;
		padding: 1.1rem 1.2rem;
		border-radius: 12px;
		background: rgb(13 22 40 / 0.92);
		border: 1px solid rgb(255 255 255 / 0.14);
		border-top: 2px solid var(--sun);
		box-shadow: var(--shadow);
	}

	.next-in {
		color: rgb(255 255 255 / 0.75);
		font-size: var(--fs-s);
	}

	.next-name {
		font-weight: 650;
		font-size: var(--fs-l);
	}

	.next .row {
		justify-content: flex-start;
		margin-top: 0.3rem;
	}

	@media (max-width: 640px) {
		.volume .vol {
			display: none;
		}
		.icon {
			width: 2.6rem;
			height: 2.6rem;
		}
		.menu {
			left: var(--gutter);
			right: var(--gutter);
		}
	}

	/* beta.49: kapea puhelin: ohjainrivi mahtuu ruutuun (liukusäädin on jo piilossa ≤ 640 px; mykistys jää näkyviin
	   mykistysvihjettä varten). */
	@media (max-width: 420px) {
		.buttons {
			gap: 0.1rem;
		}
		.icon {
			width: 2.3rem;
			height: 2.3rem;
		}
		.icon.big {
			width: 3rem;
			height: 3rem;
		}
		.volume {
			margin-left: 0;
		}
	}

	/* beta.17: Seuraavaksi-ruutu jakson lopussa. */
	.ending {
		position: absolute;
		inset: 0;
		z-index: 3;
		display: grid;
		place-items: center;
		padding: var(--gutter);
		background: rgb(6 10 20 / 0.82);
	}
	.ending-card {
		display: grid;
		grid-template-columns: minmax(0, 22rem) minmax(0, 26rem);
		gap: 1.5rem;
		align-items: center;
		max-width: 52rem;
		padding: 1.5rem;
		border-radius: 14px;
		background: rgb(13 22 40 / 0.95);
		border: 1px solid rgb(255 255 255 / 0.14);
		border-top: 2px solid var(--sun);
		box-shadow: var(--shadow);
	}
	.ending-img {
		width: 100%;
		aspect-ratio: 16 / 9;
		object-fit: cover;
		border-radius: 10px;
	}
	.ending-text {
		display: grid;
		gap: 0.55rem;
	}
	.ending-kicker {
		color: var(--sun);
		font-weight: 650;
		font-size: var(--fs-m);
	}
	.ending-name {
		font-weight: 650;
		font-size: var(--fs-l);
	}
	.ending-overview {
		color: rgb(255 255 255 / 0.8);
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.ending-in {
		color: rgb(255 255 255 / 0.75);
		font-size: var(--fs-s);
	}
	.ending .row {
		justify-content: flex-start;
		margin-top: 0.4rem;
	}
	@media (max-width: 720px) {
		.ending-card {
			grid-template-columns: 1fr;
		}
	}

	/* 1.18 (M10): arviokysely toiston lopussa. */
	.arvio-kysely {
		position: fixed;
		z-index: 40;
		left: 50%;
		bottom: 24%;
		transform: translateX(-50%);
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: center;
		gap: 0.8rem;
		max-width: min(34rem, 92vw);
		padding: 0.9rem 1.1rem;
		border-radius: 12px;
		border: 1px solid var(--line);
		background: var(--night-2);
		box-shadow: var(--shadow);
	}

	.arvio-kysely p {
		display: grid;
		gap: 0.1rem;
		margin: 0;
	}

	.arvio-kysely p span {
		font-size: var(--fs-s);
		opacity: 0.8;
	}
</style>
