<script lang="ts" module>
	// 0.42.3: välilehden tunniste suoran TV:n avaukseen. Ydin sulkee saman soittimen edellisen lähetyksen,
	// kun uusi kanava avataan; eri välilehdet ovat eri soittimia.
	const soitinTunniste = Math.random().toString(36).slice(2, 14) + Date.now().toString(36);
</script>

<script lang="ts">
	import { takaisin } from '$lib/nav';
	import { androidille, palaaSivulta } from '$lib/android';
	import { onMount, tick, untrack } from 'svelte';
	import type HlsType from 'hls.js';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError, get, post } from '$lib/api';
	import { bugReport } from '$lib/bugreport.svelte';
	import { toistoCaps } from '$lib/caps';
	import { note, playbackQuality, StallMeter } from '$lib/diagnostics';
	import { locale, t, timeOfDay } from '$lib/i18n';
	import { progressOf } from '$lib/livetv.svelte';
	import { music } from '$lib/music.svelte';
	import { session } from '$lib/session.svelte';
	import { soitin } from '$lib/soitin.svelte';
	import { kiinnitaTekstitys } from '$lib/tekstityksenKorkeus';
	import { haluaaTekstityksen, muistaTekstitys } from '$lib/tvteksti';
	import { moveFocus } from '$lib/spatial';
	import type { Channel, LivePlay } from '$lib/types';
	import CastButton from '$lib/components/CastButton.svelte';
	import ChannelMark from '$lib/components/ChannelMark.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Mainoskatko from '$lib/components/Mainoskatko.svelte';
	import { asetaAutoAlku, autoAlku, KATKOKANAVA, merkkiaani } from '$lib/katko';
	import { Logovahti } from '$lib/logovahti';

	// Suora lähetys. Ylen nettilähetys tulee sellaisenaan (kaikki laadut, ääniraidat,
	// tekstitykset ja neljän tunnin aikasiirto); antennikanavat Jellyfinin muuntamina.

	type Dir = 'ArrowUp' | 'ArrowDown' | 'ArrowLeft' | 'ArrowRight';
	type Opt = { id: number; label: string; lang: string | null };

	const id = $derived(page.params.id ?? '');

	let shell = $state<HTMLDivElement>();
	let video = $state<HTMLVideoElement>();
	let controlsEl = $state<HTMLDivElement>();
	let menuEl = $state<HTMLDivElement>();
	let playButton = $state<HTMLButtonElement>();

	let channels = $state<Channel[]>([]);
	let play = $state<LivePlay | null>(null);
	let phase = $state<'loading' | 'ready' | 'error'>('loading');
	let paused = $state(false);
	let waiting = $state(true);
	let visible = $state(true);
	let fullscreen = $state(false);
	let menu = $state<null | 'subs' | 'audio'>(null);
	let subs = $state<Opt[]>([]);
	let subIndex = $state(-1);
	let audios = $state<Opt[]>([]);
	let audioIndex = $state(-1);
	let behind = $state(0);
	let now = $state(Date.now());
	let osd = $state(false);
	/** beta.62: mainoskatkon näkymä (katsoja avaa itse). Lähetys jatkuu taustalla sumennettuna ja mykistettynä. */
	let katko = $state(false);
	let kurkistus = $state(false);
	let mykistysEnnen = false;

	/** beta.63: kanavalogon seuranta. Ohjelman aikana malli oppii logon; katkon aikana logon paluu = ohjelma jatkuu. */
	let vahti: Logovahti | null = null;
	let automaatti = $state<'valmis' | 'opettelee' | 'ei'>('ei');
	let paluuItsestaan = $state(true);
	/** Ohjelma jatkui, kun välilehti oli taustalla: palataan, kun katsoja tulee takaisin. */
	let odottaa: { kohta: number; aika: number } | null = null;
	let ilmoitus = $state('');
	let ilmoitusAjastin: ReturnType<typeof setTimeout> | undefined;
	let otsikkoEnnen = '';
	let viestit: BroadcastChannel | null = null;
	let tikki = 0;
	/** beta.66: katko alkaa itsestään kanavilla, joilla se on mitattu luotettavaksi (kanavan `autoBreak`, sekunteja). */
	let alkuItsestaan = $state(true);
	/** Logo on nähty yhtäjaksoisesti (viritys) ja ollut sen jälkeen poissa näin monta sekuntia. */
	let logoNahty = 0;
	let logoPoissa = 0;

	function aloitaKatko(): void {
		if (katko || !video) return;
		mykistysEnnen = video.muted;
		video.muted = true;
		closeMenu();
		vahti?.aloitaKatko();
		odottaa = null;
		katko = true;
		logoNahty = 0;
		logoPoissa = 0;
	}

	function lopetaKatko(): void {
		if (!katko) return;
		katko = false;
		kurkistus = false;
		odottaa = null;
		if (otsikkoEnnen) document.title = otsikkoEnnen;
		otsikkoEnnen = '';
		if (video) video.muted = mykistysEnnen;
		poke();
		tick().then(() => playButton?.focus());
	}

	function nayta(teksti: string): void {
		ilmoitus = teksti;
		clearTimeout(ilmoitusAjastin);
		ilmoitusAjastin = setTimeout(() => (ilmoitus = ''), 6000);
	}

	/** Siirtää toiston kohtaan, josta ohjelma jatkui, jos se on vielä puskurissa (muuten jatketaan suorana). */
	function palaaKohtaan(kohta: number): boolean {
		if (!video || !video.seekable.length) return false;
		const kohde = Math.max(video.seekable.start(0), kohta - 1);
		const takana = video.currentTime - kohde;
		if (takana < 0.5 || takana > 600) return false;
		video.currentTime = kohde;
		return true;
	}

	function ohjelmaJatkuu(kohta: number): void {
		if (document.hidden) {
			// Katsoja on toisessa välilehdessä (jakso tai peli): merkkiääni ja viesti, paluu kun hän tulee takaisin.
			odottaa = { kohta, aika: Date.now() };
			otsikkoEnnen ||= document.title;
			document.title = `▶ ${t.katko.jatkuu}`;
			merkkiaani();
			viestit?.postMessage({ t: 'jatkuu' });
			return;
		}
		palaaKohtaan(kohta);
		lopetaKatko();
		nayta(t.katko.jatkuu);
	}

	function logoKierros(): void {
		if (!vahti || !video || phase !== 'ready' || video.paused) return;
		if (!katko) {
			if (++tikki % 2 === 0 && !document.hidden) vahti.opi(video);
			automaatti = vahti.estetty ? 'ei' : vahti.valmis() ? 'valmis' : 'opettelee';
			katkonAlku();
			return;
		}
		if (!paluuItsestaan || odottaa || kurkistus) return;
		const kohta = vahti.tarkista(video);
		if (kohta !== null) ohjelmaJatkuu(kohta);
	}

	/**
	 * beta.66: katko alkaa itsestään, kun logo on ensin näkynyt (3 s) ja sitten ollut poissa kanavan viiveen verran.
	 * Viritys estää uuden katkon heti edellisen perään: ohjelman pitää ensin näkyä logon kanssa.
	 */
	function katkonAlku(): void {
		const viive = channel?.autoBreak;
		if (!viive || !vahti || !video || !alkuItsestaan || document.hidden || automaatti !== 'valmis') {
			logoNahty = 0;
			logoPoissa = 0;
			return;
		}
		const n = vahti.nakyy(video);
		if (n === null) return;
		if (n) {
			logoNahty++;
			logoPoissa = 0;
			return;
		}
		if (logoNahty < 3) {
			logoNahty = 0;
			return;
		}
		if (++logoPoissa >= viive) {
			note('soitin', `mainoskatko alkoi itsestään (logo poissa ${viive} s)`);
			aloitaKatko();
			nayta(t.katko.alkoi);
		}
	}

	function nakyvyys(): void {
		if (document.hidden || !odottaa) return;
		const { kohta, aika } = odottaa;
		const ehti = palaaKohtaan(kohta);
		lopetaKatko();
		nayta(ehti ? t.katko.jatkuu : t.katko.jatkuiAiemmin(Math.max(1, Math.round((Date.now() - aika) / 60_000))));
	}

	let hls: HlsType | null = null;
	/** Puskurointikatkot tämän kanavan toistossa (vikailmoitukseen, beta.13). */
	let stalls = new StallMeter();
	let hideTimer: ReturnType<typeof setTimeout> | undefined;
	let osdTimer: ReturnType<typeof setTimeout> | undefined;
	let generation = 0;
	let wakeLock: WakeLockSentinel | null = null;
	/** Kanava, jonka katkennut nettilähetys on jo avattu kerran uudelleen. */
	let reopenedFor: string | null = null;
	/** beta.64: kanava, jolla tekstitetty lähetys on jo kerran vaihdettu tekstittämättömään. */
	let tekstiVara = '';

	const channel = $derived(channels.find((c) => c.id === id) ?? null);
	/** beta.32: avauksen virhe ohjetta varten ('locked' = yksityiset kanavat lukossa). */
	let failCode = $state('');
	const current = $derived(channel?.now ?? null);
	const nextUp = $derived(channel?.upcoming?.[0] ?? null);
	const chromeVisible = $derived(visible || paused || phase !== 'ready' || menu !== null);
	const passthrough = $derived(play?.mode === 'passthrough');
	/** beta.64: antennikanavan tekstitys piirretään kuvaan palvelimella; valinta avaa lähetyksen uudelleen. */
	const poltettu = $derived(play?.subtitles?.available === true);

	async function loadChannels(): Promise<void> {
		try {
			channels = (await get<{ channels: Channel[] }>('/api/livetv/channels')).channels;
		} catch {
			/* kanavatiedot ovat lisätietoa: toisto toimii ilman niitä */
		}
	}

	// ------------------------------------------------------------------ toisto

	async function begin(channelId: string, ilmanTekstitysta = false): Promise<void> {
		// 0.23.0: puhelinsovelluksessa kanava avautuu sovelluksen omaan soittimeen.
		if (androidille({ t: 'kanava', id: channelId, nimi: channel?.name ?? '' })) {
			palaaSivulta('/tv');
			return;
		}
		const gen = ++generation;
		music.pause();
		if (katko) lopetaKatko();
		stop();
		phase = 'loading';
		waiting = true;
		stalls = new StallMeter();
		subs = [];
		audios = [];
		subIndex = -1;
		failCode = '';
		showOsd();
		try {
			const r = await post<LivePlay>(`/api/livetv/play/${channelId}`, { caps: toistoCaps(), subtitles: !ilmanTekstitysta && haluaaTekstityksen(session.me?.profile?.id), soitin: soitinTunniste });
			if (gen !== generation) {
				release(r);
				return;
			}
			play = r;
			// Tekstitetty lähetys katkesi ja kanava avattiin ilman tekstitystä: kerrotaan valikossa.
			if (ilmanTekstitysta && r.subtitles?.available) r.subtitles.failed = true;
			if (r.subtitles?.available) {
				subs = [{ id: 0, label: t.livetv.subFinnish, lang: 'fi' }];
				subIndex = r.subtitles.on ? 0 : -1;
			}
			vahti?.tallenna();
			vahti = r.mode === 'passthrough' ? null : new Logovahti(channelId);
			automaatti = 'ei';
			logoNahty = 0;
			logoPoissa = 0;
			alkuItsestaan = autoAlku(session.me?.profile?.id);
			await attach(r, gen);
			if (gen === generation) phase = 'ready';
		} catch (e) {
			note('soitin', `kanavan avaus epäonnistui: ${e instanceof ApiError ? `${e.status} ${e.code}` : e instanceof Error ? e.message : String(e)}`);
			// beta.32: yksityinen kanava lukossa (403 "…lukossa…") → oma ohje.
			if (e instanceof ApiError && e.status === 403 && String(e.data?.message ?? '').includes('lukossa')) failCode = 'locked';
			if (gen === generation) phase = 'error';
		}
	}

	async function attach(r: LivePlay, gen: number): Promise<void> {
		const el = video;
		if (!el) return;
		destroyHls();
		const Hls = (await import('hls.js')).default;
		if (gen !== generation) return;
		if (Hls.isSupported()) {
			let retries = 0;
			// Nettilähetyksessä luovutetaan nopeammin kuin hls.js:n oletuksilla (palat jopa
			// 31 s): kanava avataan uudelleen, ja ydin vaihtaa tarvittaessa antenniin.
			const quick = r.mode === 'passthrough';
			const retry = (n: number) => ({ maxNumRetry: n, retryDelayMs: 1000, maxRetryDelayMs: 4000 });
			const once = { maxNumRetry: 1, retryDelayMs: 0, maxRetryDelayMs: 0 };
			const h = new Hls({
				liveSyncDurationCount: 3,
				liveMaxLatencyDurationCount: 10,
				backBufferLength: 120,
				enableWebVTT: true,
				renderTextTracksNatively: true,
				...(quick
					? {
							fragLoadPolicy: { default: { maxTimeToFirstByteMs: 8000, maxLoadTimeMs: 20000, timeoutRetry: once, errorRetry: retry(2) } },
							playlistLoadPolicy: { default: { maxTimeToFirstByteMs: 8000, maxLoadTimeMs: 15000, timeoutRetry: once, errorRetry: retry(1) } }
						}
					: {})
			});
			h.subtitleDisplay = true;
			hls = h;
			// Raitalistat valmistuvat vasta latauksen edetessä (hls.js täyttää ne omilla
			// tapahtumillaan), eivät vielä soittolistan jäsennyksessä.
			const readAudio = () => {
				audios = h.audioTracks.map((a, i) => ({ id: i, label: audioLabel(a, i), lang: a.lang ?? null }));
				audioIndex = h.audioTrack;
			};
			const readSubs = () => {
				if (r.subtitles?.available) return;
				subs = h.subtitleTracks.map((s, i) => ({ id: i, label: s.name || s.lang || `${i + 1}`, lang: s.lang ?? null }));
				subIndex = h.subtitleTrack;
			};
			h.on(Hls.Events.AUDIO_TRACKS_UPDATED, readAudio);
			h.on(Hls.Events.SUBTITLE_TRACKS_UPDATED, readSubs);
			h.on(Hls.Events.MANIFEST_PARSED, (_e, data) => {
				// Käännöstekstitys päälle: se näkyy vain vieraskielisessä puheessa, kuten
				// televisiossakin. Ohjelmatekstityksen (kuulovammaisille) voi valita itse.
				// Valinta hls.js:n mieltymyksenä: se ehtii ennen raitojen ensimmäistä valintaa,
				// eikä hls.js kumoa sitä oletusvalinnallaan.
				const translation = data.subtitleTracks.find((s) => /käännös|översättning/i.test(s.name ?? ''));
				if (translation) h.config.subtitlePreference = { name: translation.name, lang: translation.lang };
				readAudio();
				readSubs();
				el.play().catch(() => {
					paused = true;
					waiting = false;
				});
			});
			h.on(Hls.Events.AUDIO_TRACK_SWITCHED, (_e, d) => (audioIndex = d.id));
			h.on(Hls.Events.SUBTITLE_TRACK_SWITCH, (_e, d) => {
				if (!r.subtitles?.available) subIndex = d.id;
			});
			h.on(Hls.Events.ERROR, (_e, data) => {
				if (!data.fatal) return;
				note('soitin', `hls ${data.type} ${data.details} (${r.mode})`);
				if (data.type === Hls.ErrorTypes.NETWORK_ERROR && retries++ < (r.mode === 'passthrough' ? 1 : 4)) {
					setTimeout(() => h.startLoad(), 2000);
					return;
				}
				if (data.type === Hls.ErrorTypes.MEDIA_ERROR && retries++ < 4) {
					h.recoverMediaError();
					return;
				}
				if (r.mode === 'passthrough' && reopenedFor !== id) {
					// Nettilähetys ei toivu: kanava avataan kerran uudelleen. Ydin tarkistaa
					// lähteen ja avaa tarvittaessa saman kanavan antennista.
					reopenedFor = id;
					begin(id);
					return;
				}
				if (r.subtitles?.on && tekstiVara !== id) {
					// beta.64: tekstitetty lähetys ei toivu (deplex-teksti alhaalla tai lähetyksessä ei ole
					// tekstitysraitaa): kanava avataan kerran ilman tekstitystä.
					tekstiVara = id;
					note('soitin', 'tekstitetty lähetys ei toipunut, avataan ilman tekstitystä');
					begin(id, true);
					return;
				}
				// beta.43.1: viritin vapautetaan heti, ettei toinen antennikanava jää odottamaan poistumista.
				release(play);
				play = null;
				phase = 'error';
			});
			h.loadSource(r.url);
			h.attachMedia(el);
			return;
		}
		// Safari: oma HLS-toisto hoitaa ääniraidat ja tekstitykset.
		el.src = r.url;
		el.play().catch(() => {
			paused = true;
			waiting = false;
		});
	}

	/** Ylen ääniraitojen nimet ovat "1.audio", "2.audio"…: nimeksi kieli, ja
	 *  kuvailutulkkaus (CHARACTERISTICS describes-video) omalla nimellään. */
	function audioLabel(a: { name?: string; lang?: string; characteristics?: string; attrs?: Record<string, string | undefined> }, i: number): string {
		const chars = a.characteristics ?? a.attrs?.CHARACTERISTICS ?? '';
		if (/describes-video/i.test(chars)) return t.livetv.audioDescription;
		const generic = !a.name || /^\d+\.audio$|^audio\s*\d*$/i.test(a.name);
		if (!generic) return a.name!;
		if (a.lang) {
			try {
				const n = new Intl.DisplayNames([locale], { type: 'language' }).of(a.lang);
				if (n && n.toLowerCase() !== a.lang.toLowerCase()) return n.charAt(0).toLocaleUpperCase(locale) + n.slice(1);
			} catch {
				/* tuntematon kielikoodi */
			}
			return a.lang;
		}
		return `${i + 1}`;
	}

	function destroyHls(): void {
		if (hls) {
			hls.destroy();
			hls = null;
		}
	}

	/** Jellyfinin avaama lähetys suljetaan heti, jotta viritin vapautuu. */
	function release(r: LivePlay | null): void {
		if (r?.mode === 'jellyfin' && (r.liveStreamId || r.playSessionId)) {
			api('POST', '/api/livetv/stop', { liveStreamId: r.liveStreamId, playSessionId: r.playSessionId }, { keepalive: true }).catch(() => {});
		}
	}

	function stop(): void {
		release(play);
		play = null;
		destroyHls();
		if (video) {
			video.pause();
			video.removeAttribute('src');
			video.load();
		}
		releaseWakeLock();
	}

	function zap(delta: number): void {
		if (!channels.length) return;
		const i = channels.findIndex((c) => c.id === id);
		const next = channels[(i + delta + channels.length) % channels.length];
		if (next && next.id !== id) goto(`/tv/${next.id}`, { replaceState: true });
	}

	function exit(): void {
		stop();
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
		takaisin('/tv');
	}

	// ------------------------------------------------------------------ vikailmoitus (beta.12)

	/** Suoran lähetyksen tila ilmoitushetkellä. */
	function snapshot(wasPlaying: boolean): Record<string, unknown> {
		return {
			// beta.32: yksityisen kanavan nimi ei ilmoitukseen (ydin peittää myös).
			kanava: channel && !channel.private ? { id: channel.id, nimi: channel.name } : { id },
			ohjelma: current?.name ?? undefined,
			vaihe: phase,
			toistossa: wasPlaying,
			lahde: play?.mode,
			varakanava: play?.fallback ?? false,
			avattu_uudelleen: reopenedFor === id,
			jaljessa_s: Math.round(behind),
			hlsjs: !!hls,
			kuva: video && video.videoWidth ? `${video.videoWidth}×${video.videoHeight}` : undefined,
			videoVirhe: video?.error ? { koodi: video.error.code, viesti: video.error.message || undefined } : undefined,
			valmiustila: video?.readyState,
			tekstitys: subIndex >= 0 ? subIndex : undefined,
			aani: audioIndex >= 0 ? audioIndex : undefined,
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
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
		bugReport.open('suora', { itemId: id || null, snapshot: snap });
	}

	// ------------------------------------------------------------------ tila

	function onTimeUpdate(): void {
		if (!video) return;
		const edge = hls?.liveSyncPosition ?? (video.seekable.length ? video.seekable.end(video.seekable.length - 1) : video.currentTime);
		behind = Math.max(0, (edge ?? video.currentTime) - video.currentTime);
	}

	function toLive(): void {
		if (!video) return;
		const edge = hls?.liveSyncPosition ?? (video.seekable.length ? video.seekable.end(video.seekable.length - 1) : null);
		if (edge != null) video.currentTime = edge;
		video.play().catch(() => {});
	}

	function seekBy(delta: number): void {
		if (!video || !passthrough || !video.seekable.length) return;
		const start = video.seekable.start(0);
		const end = hls?.liveSyncPosition ?? video.seekable.end(video.seekable.length - 1);
		video.currentTime = Math.min(end, Math.max(start, video.currentTime + delta));
		poke();
	}

	function toggle(): void {
		if (!video || phase !== 'ready') return;
		if (video.paused) video.play().catch(() => {});
		else video.pause();
	}

	function chooseSub(i: number): void {
		closeMenu();
		if (poltettu) {
			// Tekstitys on kuvassa: valinta muistiin ja lähetys auki uudelleen (toinen kanavalähde).
			const paalle = i >= 0;
			tekstiVara = '';
			muistaTekstitys(session.me?.profile?.id, paalle);
			if (paalle !== (play?.subtitles?.on === true)) void begin(id);
			return;
		}
		subIndex = i;
		if (hls) hls.subtitleTrack = i;
		else if (video) Array.from(video.textTracks).forEach((tt, k) => (tt.mode = k === i ? 'showing' : 'disabled'));
	}

	function chooseAudio(i: number): void {
		closeMenu();
		if (hls) hls.audioTrack = i;
		audioIndex = i;
	}

	async function openMenu(which: 'subs' | 'audio'): Promise<void> {
		if (!hls && which === 'subs' && video && !poltettu) {
			subs = Array.from(video.textTracks).map((tt, i) => ({ id: i, label: tt.label || tt.language, lang: tt.language }));
		}
		menu = menu === which ? null : which;
		poke();
		await tick();
		(menuEl?.querySelector<HTMLButtonElement>('[aria-checked="true"]') ?? menuEl?.querySelector<HTMLButtonElement>('button'))?.focus();
	}

	function closeMenu(): void {
		const which = menu;
		menu = null;
		if (which) controlsEl?.querySelector<HTMLButtonElement>(`[data-menu="${which}"]`)?.focus();
	}

	function toggleFullscreen(): void {
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
		else shell?.requestFullscreen?.().catch(() => {});
	}

	function poke(): void {
		visible = true;
		clearTimeout(hideTimer);
		hideTimer = setTimeout(() => {
			if (!paused && menu === null) visible = false;
		}, 4000);
	}

	/** Kanavan tunnus ruudulla hetken kanavaa vaihdettaessa. */
	function showOsd(): void {
		osd = true;
		clearTimeout(osdTimer);
		osdTimer = setTimeout(() => (osd = false), 4500);
	}

	async function acquireWakeLock(): Promise<void> {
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
		wakeLock?.release().catch(() => {});
		wakeLock = null;
	}

	function onKey(e: KeyboardEvent): void {
		// Vikailmoituksen lomake on auki: näppäimet kuuluvat sille, ei soittimelle.
		if (bugReport.isOpen) return;
		if (e.altKey || e.ctrlKey || e.metaKey) return;
		const k = e.key;
		// beta.62: mainoskatkon aikana näppäimet kuuluvat katkonäkymälle; Esc ja Takaisin palaavat lähetykseen.
		if (katko) {
			if (k === 'Escape' || k === 'GoBack' || k === 'BrowserBack') {
				e.preventDefault();
				e.stopPropagation();
				lopetaKatko();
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
		if (k === 'ChannelUp' || k === 'PageUp') {
			take();
			zap(1);
			return;
		}
		if (k === 'ChannelDown' || k === 'PageDown') {
			take();
			zap(-1);
			return;
		}
		if (k === ' ' || k === 'k' || k === 'MediaPlayPause') {
			take();
			toggle();
			poke();
			return;
		}
		if (k === 'f') {
			take();
			toggleFullscreen();
			return;
		}
		if (k === 'Enter' && (wasHidden || !inControls)) {
			take();
			poke();
			playButton?.focus();
			return;
		}
		if (k.startsWith('Arrow')) {
			take();
			poke();
			// Ohjaimet piilossa: ylös ja alas vaihtavat kanavaa, sivuttain siirrytään ajassa.
			if (wasHidden || !inControls) {
				if (k === 'ArrowUp') zap(1);
				else if (k === 'ArrowDown') zap(-1);
				else seekBy(k === 'ArrowLeft' ? -30 : 30);
				return;
			}
			moveFocus(k as Dir, menu && menuEl ? menuEl : controlsEl);
			return;
		}
		poke();
	}

	$effect(() => {
		const channelId = id;
		untrack(() => {
			reopenedFor = null;
			tekstiVara = '';
			begin(channelId);
		});
	});

	// beta.42: tekstityksen nosto profiilin asetuksesta (hls.js lisää tekstitysraidat ja -rivit lähetyksen aikana).
	$effect(() => {
		if (!video) return;
		void soitin.lift; // riippuvuus: asetuksen muuttuessa raidat sovitetaan uudelleen
		const k = kiinnitaTekstitys(video, () => soitin.lift);
		return () => k.poista();
	});

	onMount(() => {
		loadChannels();
		const refresh = setInterval(() => {
			now = Date.now();
			loadChannels();
		}, 60_000);
		const clock = setInterval(() => (now = Date.now()), 15_000);
		const logo = setInterval(logoKierros, 1000);
		viestit = typeof BroadcastChannel === 'undefined' ? null : new BroadcastChannel(KATKOKANAVA);
		document.addEventListener('visibilitychange', nakyvyys);
		const onFs = () => (fullscreen = !!document.fullscreenElement);
		const onHide = () => release(play);
		window.addEventListener('keydown', onKey, { capture: true });
		document.addEventListener('fullscreenchange', onFs);
		window.addEventListener('pagehide', onHide);
		return () => {
			generation++;
			clearInterval(refresh);
			clearInterval(clock);
			clearInterval(logo);
			clearTimeout(ilmoitusAjastin);
			document.removeEventListener('visibilitychange', nakyvyys);
			viestit?.close();
			viestit = null;
			vahti?.tallenna();
			if (otsikkoEnnen) document.title = otsikkoEnnen;
			clearTimeout(hideTimer);
			clearTimeout(osdTimer);
			window.removeEventListener('keydown', onKey, { capture: true });
			document.removeEventListener('fullscreenchange', onFs);
			window.removeEventListener('pagehide', onHide);
			stop();
		};
	});
</script>

<svelte:head>
	<title>{channel ? `${channel.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="player" class:idle={!chromeVisible && !katko} class:katkolla={katko} bind:this={shell} onmousemove={poke} ontouchstart={poke} data-keys="oma">
	<!-- svelte-ignore a11y_media_has_caption -->
	<video
		bind:this={video}
		class:sumea={katko && !kurkistus}
		playsinline
		autoplay
		onclick={toggle}
		ondblclick={toggleFullscreen}
		onplaying={() => {
			stalls.playing();
			waiting = false;
			paused = false;
			acquireWakeLock();
			poke();
		}}
		onpause={() => {
			paused = true;
			visible = true;
		}}
		onplay={() => (paused = false)}
		onwaiting={() => {
			waiting = true;
			stalls.waiting();
		}}
		oncanplay={() => {
			waiting = false;
			stalls.resumed();
		}}
		ontimeupdate={onTimeUpdate}
	></video>

	{#if katko}
		<Mainoskatko
			profiili={session.me?.profile?.id}
			{automaatti}
			bind:paluu={paluuItsestaan}
			autoKanava={!!channel?.autoBreak}
			bind:alkuItsestaan={() => alkuItsestaan, (v) => ((alkuItsestaan = v), asetaAutoAlku(session.me?.profile?.id, v))}
			onlopeta={lopetaKatko} onkurkista={(p) => (kurkistus = p)} />
	{/if}
	{#if ilmoitus}
		<p class="katkoilmoitus" role="status" data-katko-ilmoitus>{ilmoitus}</p>
	{/if}

	{#if waiting && phase !== 'error'}
		<div class="spinner" role="status" aria-label={t.app.loading}></div>
	{/if}

	{#if osd && channel}
		<div class="osd" aria-hidden="true">
			<ChannelMark name={channel.name} number={channel.number} image={channel.image} size="l" />
		</div>
	{/if}

	{#if phase === 'error'}
		<div class="failure" role="alert">
			<h1 class="title-font">{t.livetv.failed}</h1>
			<p class="muted" data-syy>
				{#if failCode === 'locked'}{t.livetv.privateLocked}{:else if channel?.works === false}{t.livetv.notWorkingHint(channel.problem ?? '')}{:else}{t.livetv.failedHint}{/if}
			</p>
			<div class="row">
				<button class="btn primary" type="button" onclick={() => begin(id)} data-autofocus>{t.player.retry}</button>
				<button class="btn" type="button" onclick={exit}>{t.player.back}</button>
				<button class="btn quiet" type="button" onclick={reportBug}><Icon name="bug" />{t.bug.button}</button>
			</div>
		</div>
	{/if}

	<div class="chrome" class:shown={chromeVisible}>
		<div class="top">
			<button class="icon" type="button" onclick={exit} aria-label={t.player.back}><Icon name="back" size="1.5em" /></button>
			<div class="titles">
				<p class="title">{channel?.name ?? ''}</p>
				{#if current}<p class="sub">{current.name}</p>{/if}
				{#if play?.fallback}<p class="note">{t.livetv.fallbackHint}</p>{/if}
			</div>
			{#if play?.fallback}
				<p class="method vara">{t.livetv.source.vara}</p>
			{:else if play && session.me?.account.isAdmin}
				<p class="method">{play.mode === 'passthrough' ? t.livetv.source.netti : t.livetv.source.antenni}</p>
			{/if}
		</div>

		<div class="bottom" bind:this={controlsEl}>
			{#if current}
				<div class="programme">
					<div class="now">
						<span class="label">{t.livetv.onAir}</span>
						<span class="pname title-font">{current.name}</span>
						<span class="ptime">{timeOfDay(current.start)}–{timeOfDay(current.end)}</span>
					</div>
					{#if nextUp}
						<div class="nexto">
							<span class="label">{t.livetv.next}</span>
							<span>{timeOfDay(nextUp.start)} {nextUp.name}</span>
						</div>
					{/if}
					<span class="track" aria-hidden="true"><span class="fill" style:--p={progressOf(current, now)}></span></span>
				</div>
			{/if}
			<div class="buttons">
				<button class="icon" type="button" onclick={() => zap(-1)} aria-label={t.livetv.channelDown} disabled={channels.length < 2}>
					<Icon name="chevronDown" size="1.5em" />
				</button>
				<button class="icon big" type="button" bind:this={playButton} onclick={toggle} aria-label={paused ? t.player.play : t.player.pause} disabled={phase !== 'ready'}>
					<Icon name={paused ? 'play' : 'pause'} size="1.7em" />
				</button>
				<button class="icon" type="button" onclick={() => zap(1)} aria-label={t.livetv.channelUp} disabled={channels.length < 2}>
					<Icon name="chevronUp" size="1.5em" />
				</button>
				{#if behind > 45}
					<button class="btn live" type="button" onclick={toLive}>
						<span class="dot" aria-hidden="true"></span>{t.livetv.backToLive}
						<span class="lag">{t.livetv.behindLive(Math.round(behind / 60))}</span>
					</button>
				{/if}
				<span class="spacer"></span>
				{#if !passthrough}
					<button class="btn katkonappi" type="button" onclick={aloitaKatko} disabled={phase !== 'ready'} data-katko-avaa>{t.katko.nappi}</button>
				{/if}
				<button class="icon tipped" type="button" onclick={reportBug} aria-label={t.bug.button} data-tip={t.bug.button}>
					<Icon name="bug" size="1.45em" />
				</button>
				{#if subs.length}
					<button class="icon" type="button" data-menu="subs" class:on={subIndex >= 0} aria-haspopup="menu" aria-expanded={menu === 'subs'} aria-label={t.player.subtitles} onclick={() => openMenu('subs')}>
						<Icon name="subtitles" size="1.5em" />
					</button>
				{/if}
				{#if audios.length > 1}
					<button class="icon" type="button" data-menu="audio" aria-haspopup="menu" aria-expanded={menu === 'audio'} aria-label={t.player.audio} onclick={() => openMenu('audio')}>
						<Icon name="audio" size="1.5em" />
					</button>
				{/if}
				<CastButton live body={() => ({ channelId: id })} onbefore={() => stop()} onstarted={() => goto('/tv', { replaceState: true })} />
				<button class="icon" type="button" onclick={toggleFullscreen} aria-label={fullscreen ? t.player.exitFullscreen : t.player.fullscreen}>
					<Icon name={fullscreen ? 'fullscreenExit' : 'fullscreen'} size="1.5em" />
				</button>
			</div>
		</div>
	</div>

	{#if menu}
		<div class="menu" role="menu" bind:this={menuEl}>
			{#if menu === 'subs'}
				<p class="menu-title">{t.player.subtitles}</p>
				<button type="button" role="menuitemradio" aria-checked={subIndex < 0} onclick={() => chooseSub(-1)}>
					<span class="mark">{#if subIndex < 0}<Icon name="check" />{/if}</span>{t.player.noSubtitles}
				</button>
				{#each subs as s (s.id)}
					<button type="button" role="menuitemradio" aria-checked={subIndex === s.id} onclick={() => chooseSub(s.id)}>
						<span class="mark">{#if subIndex === s.id}<Icon name="check" />{/if}</span>{s.label}
					</button>
				{/each}
				{#if poltettu}
					<p class="menu-note" data-teksti-huomio>{play?.subtitles?.failed ? t.livetv.subFailed : t.livetv.subSwitchNote}</p>
				{/if}
			{:else}
				<p class="menu-title">{t.player.audio}</p>
				{#each audios as a (a.id)}
					<button type="button" role="menuitemradio" aria-checked={audioIndex === a.id} onclick={() => chooseAudio(a.id)}>
						<span class="mark">{#if audioIndex === a.id}<Icon name="check" />{/if}</span>{a.label}
					</button>
				{/each}
			{/if}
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

	/* beta.62: mainoskatko. Lähetys jää taustalle sumennettuna; ohjaimet väistyvät katkonäkymän tieltä. */
	video {
		transition:
			filter 0.5s,
			transform 0.5s;
	}
	video.sumea {
		filter: blur(34px) brightness(0.42) saturate(0.7);
		transform: scale(1.12);
	}
	.player.katkolla .chrome,
	.player.katkolla .osd {
		display: none;
	}
	.katkoilmoitus {
		position: absolute;
		top: clamp(0.8rem, 3vw, 2rem);
		left: 50%;
		z-index: 6;
		margin: 0;
		padding: 0.5rem 1.1rem;
		border-radius: 999px;
		background: rgb(0 0 0 / 0.7);
		transform: translateX(-50%);
		pointer-events: none;
	}
	.katkonappi {
		padding: 0.45rem 0.9rem;
		font-size: 0.9rem;
	}

	video {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: contain;
		background: #000;
	}

	.osd {
		position: absolute;
		top: 1.6rem;
		right: var(--gutter);
		z-index: 2;
		animation: osd 4.5s var(--ease) forwards;
		pointer-events: none;
	}

	@keyframes osd {
		0% {
			opacity: 0;
			transform: translateY(-6px);
		}
		8%,
		80% {
			opacity: 1;
			transform: none;
		}
		100% {
			opacity: 0;
		}
	}

	.chrome {
		position: absolute;
		inset: 0;
		display: grid;
		grid-template-rows: auto 1fr auto;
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
	}

	.sub {
		color: rgb(255 255 255 / 0.75);
	}

	.method {
		margin-left: auto;
		flex: none;
		font-size: var(--fs-xs);
		color: rgb(255 255 255 / 0.7);
		border: 1px solid rgb(255 255 255 / 0.25);
		border-radius: 999px;
		padding: 0.2rem 0.7rem;
	}

	.method.vara {
		color: var(--sun);
		border-color: var(--sun);
	}

	.note {
		margin-top: 0.2rem;
		max-width: 46ch;
		font-size: var(--fs-s);
		color: rgb(255 255 255 / 0.7);
	}

	.bottom {
		grid-row: 3;
		padding: 4rem var(--gutter) 1.4rem;
		background: linear-gradient(0deg, rgb(0 0 0 / 0.82), transparent);
	}

	.programme {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: end;
		gap: 0.4rem 2rem;
		margin-bottom: 0.6rem;
	}

	.now,
	.nexto {
		display: grid;
		gap: 0.1rem;
		min-width: 0;
	}

	.nexto {
		text-align: right;
		color: rgb(255 255 255 / 0.78);
		font-size: var(--fs-s);
	}

	.label {
		font-size: var(--fs-xs);
		letter-spacing: 0.04em;
		color: var(--sun);
	}

	.pname {
		font-size: var(--fs-2xl);
		line-height: 1.1;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.ptime {
		font-variant-numeric: tabular-nums;
		color: rgb(255 255 255 / 0.8);
	}

	.track {
		grid-column: 1 / -1;
		position: relative;
		height: 3px;
		border-radius: 2px;
		background: rgb(255 255 255 / 0.2);
	}

	.fill {
		position: absolute;
		inset: 0 auto 0 0;
		width: calc(var(--p) * 100%);
		border-radius: 2px;
		background: var(--sun);
		box-shadow: 0 0 12px var(--sun-soft);
	}

	.buttons {
		display: flex;
		align-items: center;
		gap: 0.3rem;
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

	.player :global(.icon) {
		color: #f4f6f8;
	}

	.btn.live {
		margin-left: 0.6rem;
		background: rgb(0 0 0 / 0.4);
		border-color: rgb(255 255 255 / 0.3);
		color: #f4f6f8;
	}

	.dot {
		width: 0.55rem;
		height: 0.55rem;
		border-radius: 50%;
		background: var(--lingon);
	}

	.lag {
		font-weight: 400;
		color: rgb(255 255 255 / 0.7);
		font-size: var(--fs-s);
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
		max-width: 16rem;
		padding: 0.45rem 0.8rem 0.6rem;
		font-size: var(--fs-s);
		color: rgb(255 255 255 / 0.6);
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

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.7rem;
		justify-content: center;
	}

	@media (max-width: 640px) {
		.icon {
			width: 2.6rem;
			height: 2.6rem;
		}
		.nexto {
			display: none;
		}
		.pname {
			font-size: var(--fs-xl);
		}
		.lag {
			display: none;
		}
		.menu {
			left: var(--gutter);
			right: var(--gutter);
		}
	}
</style>
