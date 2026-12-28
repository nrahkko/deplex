import { androidille } from './android';
import { api, get, post, sized } from './api';
import { detectCaps, type Caps } from './caps';
import { TICKS } from './format';
import type { AlbumDetail, Item, PlaybackStart } from './types';

/**
 * Musiikkisoitin: yksi äänielementti koko sovellukselle, jono ja raportointi.
 *
 * Soitin elää sivujen yli (pienoissoitin näkyy kaikkialla paitsi videosoittimessa).
 * Suora toisto kelaa tiedostossa; lennossa muunnettu kappale (esim. FLAC
 * selaimelle, joka ei sitä osaa) kelataan pyytämällä uusi muunnos halutusta kohdasta.
 */

type Phase = 'idle' | 'loading' | 'playing' | 'paused' | 'ended' | 'error';

const VOLUME_KEY = 'media.musiikki.aani';
const REPORT_EVERY_MS = 10_000;

function minimalCaps(): Caps {
	return { hevc: false, av1: false, vp9: false, mkv: false, webm: false, ac3: false, eac3: false, opus: false, flac: false, hlsNative: false, dovi5: false, dovi8: false, natiivi: false, kuvatekstit: false, aaniraidat: false };
}

/** Hiljainen WAV blob-osoitteena: iOS sallii äänen vain, jos elementti käynnistyy käyttäjän painalluksesta. */
function silentWav(): string {
	const samples = 800;
	const buf = new ArrayBuffer(44 + samples);
	const v = new DataView(buf);
	const text = (o: number, s: string) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
	text(0, 'RIFF');
	v.setUint32(4, 36 + samples, true);
	text(8, 'WAVE');
	text(12, 'fmt ');
	v.setUint32(16, 16, true);
	v.setUint16(20, 1, true);
	v.setUint16(22, 1, true);
	v.setUint32(24, 8000, true);
	v.setUint32(28, 8000, true);
	v.setUint16(32, 1, true);
	v.setUint16(34, 8, true);
	text(36, 'data');
	v.setUint32(40, samples, true);
	for (let i = 0; i < samples; i++) v.setUint8(44 + i, 128);
	return URL.createObjectURL(new Blob([buf], { type: 'audio/wav' }));
}

export function shuffled<T>(list: T[]): T[] {
	const a = [...list];
	for (let i = a.length - 1; i > 0; i--) {
		const j = Math.floor(Math.random() * (i + 1));
		[a[i], a[j]] = [a[j], a[i]];
	}
	return a;
}

/** Kappaleen esittäjät yhtenä rivinä. */
export function artistLine(item: Item | null | undefined): string {
	if (!item) return '';
	const names = (item.artists?.length ? item.artists : item.albumArtists)?.map((a) => a.name) ?? [];
	return names.length ? names.join(', ') : (item.albumArtist ?? '');
}

class MusicPlayer {
	queue = $state<Item[]>([]);
	index = $state(0);
	phase = $state<Phase>('idle');
	/** Sijainti sekunteina kappaleen alusta (myös muunnetussa toistossa). */
	time = $state(0);
	duration = $state(0);
	buffered = $state(0);
	waiting = $state(false);
	volume = $state(1);
	muted = $state(false);

	current = $derived<Item | null>(this.queue[this.index] ?? null);
	active = $derived(this.queue.length > 0);
	hasNext = $derived(this.index < this.queue.length - 1);
	/** Toistetaan tai ollaan aloittamassa: tauko-painike näytetään. */
	playing = $derived(this.phase === 'playing' || this.phase === 'loading');

	private el: HTMLAudioElement | null = null;
	private unlock: string | null = null;
	/** Kappale, jota elementti soittaa juuri nyt (raportit menevät sille, vaikka jono jo vaihtui). */
	private now: { item: Item; pb: PlaybackStart; offset: number } | null = null;
	private pendingSeek = 0;
	private generation = 0;
	private reportedStart = false;
	private reportedStop = true;
	private triedFallback = false;
	private failures = 0;
	private timer: ReturnType<typeof setInterval> | undefined;
	private skipTimer: ReturnType<typeof setTimeout> | undefined;

	// ------------------------------------------------------------------ julkinen

	/** Soittaa listan kappaleet kohdasta `start` alkaen. Muut kuin kappaleet ohitetaan. */
	play(items: Item[], start = 0): void {
		const list = items.filter((i) => i.type === 'track');
		if (!list.length) return;
		const first = items[start];
		const index = first ? Math.max(0, list.indexOf(first)) : 0;
		// 0.23.0: puhelinsovelluksessa musiikki soi sovelluksen omalla soittimella (taustalla, lukitusnäytöllä).
		if (androidille({ t: 'musiikki', kappaleet: list, alku: index })) return;
		this.prime();
		this.queue = list;
		this.index = index;
		this.failures = 0;
		this.load(0);
	}

	async playAlbum(albumId: string, shuffle = false): Promise<void> {
		this.prime();
		const r = await get<{ album: AlbumDetail; tracks: Item[] }>(`/api/music/albums/${albumId}`);
		this.play(shuffle ? shuffled(r.tracks) : r.tracks);
	}

	async playArtist(artistId: string, shuffle = false): Promise<void> {
		this.prime();
		const q = new URLSearchParams({ artistId, limit: '300' });
		if (shuffle) q.set('shuffle', 'true');
		const r = await get<{ items: Item[] }>(`/api/music/tracks?${q}`);
		this.play(r.items);
	}

	/** Koko kirjasto sekoitettuna (enintään 300 kappaletta kerrallaan). */
	async shuffleLibrary(libraryId: string): Promise<void> {
		this.prime();
		const q = new URLSearchParams({ parentId: libraryId, shuffle: 'true', limit: '300' });
		const r = await get<{ items: Item[] }>(`/api/music/tracks?${q}`);
		this.play(r.items);
	}

	toggle(): void {
		if (!this.active) return;
		const el = this.element();
		if (this.phase === 'ended' || this.phase === 'error') {
			this.load(0);
			return;
		}
		if (el.paused) {
			el.play().catch(() => (this.phase = 'paused'));
		} else {
			this.pause();
		}
	}

	pause(): void {
		if (this.el && !this.el.paused) this.el.pause();
	}

	next(): void {
		if (!this.hasNext) return;
		this.index += 1;
		this.load(0);
	}

	previous(): void {
		if (this.time > 3 || this.index === 0) {
			this.seek(0);
			return;
		}
		this.index -= 1;
		this.load(0);
	}

	jump(i: number): void {
		if (i < 0 || i >= this.queue.length) return;
		this.index = i;
		this.failures = 0;
		this.load(0);
	}

	seek(seconds: number): void {
		const now = this.now;
		if (!now || !this.el) return;
		const d = this.duration || 0;
		const s = Math.max(0, d ? Math.min(seconds, d - 0.5) : seconds);
		if (now.pb.kind === 'direct') {
			this.el.currentTime = s;
			this.time = s;
			if (this.reportedStart) this.report('progress');
		} else {
			// Muunnettua virtaa ei voi kelata: uusi muunnos alkaa halutusta kohdasta.
			this.load(s);
		}
	}

	setVolume(v: number): void {
		const el = this.element();
		el.volume = Math.min(1, Math.max(0, v));
		el.muted = v === 0;
	}

	toggleMute(): void {
		const el = this.element();
		el.muted = !el.muted;
	}

	/** Lopettaa toiston ja tyhjentää jonon (profiilin vaihto, uloskirjautuminen). */
	stop(): void {
		this.generation++;
		clearTimeout(this.skipTimer);
		this.reportStop();
		if (this.el) {
			this.el.pause();
			this.el.removeAttribute('src');
			this.el.load();
		}
		this.now = null;
		this.queue = [];
		this.index = 0;
		this.phase = 'idle';
		this.time = 0;
		this.duration = 0;
		this.buffered = 0;
		this.waiting = false;
		this.clearMediaSession();
	}

	// ------------------------------------------------------------------ lataus

	private element(): HTMLAudioElement {
		if (this.el) return this.el;
		const el = new Audio();
		el.preload = 'auto';
		// 1.9: Radiopajan soitin (live-radio, podcast) ja musiikki eivät soi päällekkäin.
		window.addEventListener('media-soitto', (e) => {
			if ((e as CustomEvent).detail !== 'music' && this.active) this.stop();
		});
		try {
			const saved = JSON.parse(localStorage.getItem(VOLUME_KEY) ?? 'null');
			if (saved) {
				el.volume = Math.min(1, Math.max(0, Number(saved.volume) || 1));
				el.muted = !!saved.muted;
			}
		} catch {
			/* oletukset */
		}
		this.volume = el.volume;
		this.muted = el.muted;
		el.addEventListener('loadedmetadata', this.onMetadata);
		el.addEventListener('playing', this.onPlaying);
		el.addEventListener('pause', this.onPause);
		el.addEventListener('waiting', () => (this.waiting = true));
		el.addEventListener('canplay', () => (this.waiting = false));
		el.addEventListener('timeupdate', this.onTime);
		el.addEventListener('durationchange', this.onDuration);
		el.addEventListener('progress', this.onProgress);
		el.addEventListener('ended', this.onEnded);
		el.addEventListener('error', this.onError);
		el.addEventListener('volumechange', this.onVolume);
		window.addEventListener('pagehide', () => this.reportStop());
		this.el = el;
		return el;
	}

	/**
	 * Avaa äänen käyttäjän painalluksen aikana: palvelimen vastausta odottaessa
	 * painallus on jo ohi, ja iOS estäisi toiston.
	 */
	private prime(): void {
		const el = this.element();
		window.dispatchEvent(new CustomEvent('media-soitto', { detail: 'music' }));
		if (this.unlock || this.now) return;
		this.unlock = silentWav();
		el.src = this.unlock;
		el.play().catch(() => {});
	}

	private async load(at: number, fallback = false): Promise<void> {
		const item = this.current;
		if (!item) return;
		const gen = ++this.generation;
		clearTimeout(this.skipTimer);
		this.reportStop();
		const el = this.element();
		this.phase = 'loading';
		this.waiting = true;
		this.time = at;
		this.buffered = 0;
		this.duration = (item.runtimeTicks ?? 0) / TICKS;
		if (!fallback) this.triedFallback = false;
		this.setMediaSession(item);
		try {
			const body: Record<string, unknown> = { caps: fallback ? minimalCaps() : detectCaps() };
			if (at > 0) body.startTicks = Math.round(at * TICKS);
			const pb = await post<PlaybackStart>(`/api/playback/${item.id}`, body);
			if (gen !== this.generation) return;
			const direct = pb.kind === 'direct';
			this.now = { item, pb, offset: direct ? 0 : at };
			this.pendingSeek = direct ? at : 0;
			if (pb.durationTicks) this.duration = pb.durationTicks / TICKS;
			this.reportedStart = false;
			this.reportedStop = false;
			el.src = pb.url;
			el.load();
			await el.play();
		} catch (e) {
			if (gen !== this.generation) return;
			if (e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'AbortError')) {
				// Selain esti automaattisen toiston: käyttäjä painaa Toista.
				this.phase = 'paused';
				this.waiting = false;
				return;
			}
			// Tiedostovirheen hoitaa elementin error-tapahtuma (muunnos tai seuraava kappale).
			if (e instanceof DOMException && e.name === 'NotSupportedError') return;
			this.failed();
		}
	}

	private failed(): void {
		this.phase = 'error';
		this.waiting = false;
		this.reportStop(true);
		this.failures += 1;
		// Rikkinäinen tiedosto ei pysäytä jonoa, mutta kolme peräkkäistä virhettä pysäyttää.
		if (this.hasNext && this.failures < 3) {
			const gen = this.generation;
			this.skipTimer = setTimeout(() => gen === this.generation && this.next(), 1800);
		}
	}

	// ------------------------------------------------------------------ elementin tapahtumat

	private onMetadata = (): void => {
		const el = this.el;
		if (!el) return;
		if (this.pendingSeek > 0) {
			el.currentTime = this.pendingSeek;
			this.pendingSeek = 0;
		}
		if (this.now?.pb.kind === 'direct' && Number.isFinite(el.duration) && el.duration > 0) this.duration = el.duration;
	};

	private onPlaying = (): void => {
		if (!this.now) return;
		this.phase = 'playing';
		this.waiting = false;
		this.failures = 0;
		if (!this.reportedStart) {
			this.reportedStart = true;
			this.report('start');
		}
		this.setMediaSession(this.now.item);
		clearInterval(this.timer);
		this.timer = setInterval(() => {
			if (this.el && !this.el.paused && this.reportedStart && !this.reportedStop) this.report('progress');
		}, REPORT_EVERY_MS);
	};

	private onPause = (): void => {
		clearInterval(this.timer);
		if (!this.now || this.el?.ended) return;
		if (this.phase === 'playing' || this.phase === 'loading') this.phase = 'paused';
		if (this.reportedStart && !this.reportedStop) this.report('progress');
		this.positionState();
	};

	private onTime = (): void => {
		if (!this.el || !this.now) return;
		this.time = this.now.offset + this.el.currentTime;
	};

	private onDuration = (): void => {
		const el = this.el;
		if (el && this.now?.pb.kind === 'direct' && Number.isFinite(el.duration) && el.duration > 0) this.duration = el.duration;
	};

	private onProgress = (): void => {
		const el = this.el;
		if (!el || !el.buffered.length || !this.now) return;
		this.buffered = this.now.offset + el.buffered.end(el.buffered.length - 1);
	};

	private onEnded = (): void => {
		// Hiljainen avausääni päättyy heti; se ei saa siirtää jonoa eteenpäin.
		if (!this.now || this.el?.src === this.unlock) return;
		clearInterval(this.timer);
		this.reportStop();
		if (this.hasNext) {
			this.next();
			return;
		}
		this.phase = 'ended';
		this.time = this.duration;
	};

	private onError = (): void => {
		const now = this.now;
		if (!now || this.el?.src === this.unlock) return;
		if (now.pb.kind === 'direct' && !this.triedFallback) {
			// Selain ei osannutkaan tiedostoa: pyydetään muunnos mp3:ksi samasta kohdasta.
			this.triedFallback = true;
			this.load(this.time, true);
			return;
		}
		this.failed();
	};

	private onVolume = (): void => {
		if (!this.el) return;
		this.volume = this.el.volume;
		this.muted = this.el.muted;
		try {
			localStorage.setItem(VOLUME_KEY, JSON.stringify({ volume: this.volume, muted: this.muted }));
		} catch {
			/* ei tallennusta */
		}
	};

	// ------------------------------------------------------------------ raportointi

	private report(event: 'start' | 'progress' | 'stop', keepalive = false, failed = false): void {
		const now = this.now;
		if (!now) return;
		const position = event === 'stop' && this.el?.ended ? this.duration : this.time;
		api(
			'POST',
			'/api/playback/report',
			{
				event,
				itemId: now.item.id,
				mediaSourceId: now.pb.mediaSourceId,
				playSessionId: now.pb.playSessionId,
				positionTicks: Math.round(position * TICKS),
				isPaused: this.el?.paused ?? true,
				playMethod: now.pb.playMethod,
				failed: failed || undefined
			},
			{ keepalive }
		).catch(() => {});
	}

	private reportStop(failed = false): void {
		clearInterval(this.timer);
		if (!this.now || this.reportedStop) return;
		this.reportedStop = true;
		this.report('stop', true, failed);
	}

	// ------------------------------------------------------------------ järjestelmän mediaohjaimet

	private setMediaSession(item: Item): void {
		if (!('mediaSession' in navigator)) return;
		try {
			const art = sized(item.images.poster, 512);
			navigator.mediaSession.metadata = new MediaMetadata({
				title: item.name,
				artist: artistLine(item),
				album: item.album ?? '',
				artwork: art ? [{ src: new URL(art, location.origin).href, sizes: '512x512' }] : []
			});
			const ms = navigator.mediaSession;
			ms.setActionHandler('play', () => this.toggle());
			ms.setActionHandler('pause', () => this.pause());
			ms.setActionHandler('previoustrack', () => this.previous());
			ms.setActionHandler('nexttrack', this.hasNext ? () => this.next() : null);
			ms.setActionHandler('seekbackward', () => this.seek(this.time - 10));
			ms.setActionHandler('seekforward', () => this.seek(this.time + 10));
			ms.setActionHandler('seekto', (d) => d.seekTime != null && this.seek(d.seekTime));
			ms.setActionHandler('stop', () => this.stop());
		} catch {
			/* ei tuettu */
		}
	}

	private positionState(): void {
		try {
			if ('mediaSession' in navigator && this.duration > 0) {
				navigator.mediaSession.setPositionState({ duration: this.duration, position: Math.min(this.time, this.duration), playbackRate: 1 });
			}
		} catch {
			/* ei tuettu */
		}
	}

	private clearMediaSession(): void {
		if (!('mediaSession' in navigator)) return;
		try {
			navigator.mediaSession.metadata = null;
			for (const a of ['play', 'pause', 'previoustrack', 'nexttrack', 'seekbackward', 'seekforward', 'seekto', 'stop'] as MediaSessionAction[]) {
				navigator.mediaSession.setActionHandler(a, null);
			}
		} catch {
			/* ei tuettu */
		}
	}
}

export const music = new MusicPlayer();
