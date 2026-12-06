/**
 * 1.9: Radiopajan soitin — live-radio ja podcast-jaksot. Oma äänielementti, joka soi sivulta toiselle siirryttäessä.
 * Musiikin soitin ja tämä eivät soi yhtä aikaa: kumpi tahansa aloittaa, toinen pysähtyy (tapahtuma `media-soitto`).
 * Jakson kohta tallennetaan profiilille 15 s välein, tauolla ja lopussa (jatka siitä mihin jäit).
 */
import { api } from './api';

export interface GuideNow {
	title: string;
	artist: string;
	source: string;
	age: number;
}

export interface GuideChannel {
	id: number;
	name: string;
	genre: string;
	hls: boolean;
	now: GuideNow | null;
	history: { artist: string; title: string; source: string; started_at: number }[];
}

export interface Podcast {
	id: number;
	title: string;
	author: string;
	description: string;
	hasCover: boolean;
	ready: number;
	keep: number;
	error: string | null;
}

export interface Episode {
	id: number;
	title: string;
	description: string;
	published: number;
	duration: number;
	state: string;
	ready: boolean;
	position: number;
	played: boolean;
}

type Phase = 'idle' | 'loading' | 'playing' | 'paused' | 'error';

export const SOITTO = 'media-soitto';
const SAVE_EVERY = 15_000;

class RadiopajaSoitin {
	kind = $state<'live' | 'podcast' | null>(null);
	title = $state('');
	subtitle = $state('');
	cover = $state<string | null>(null);
	channelId = $state<number | null>(null);
	episodeId = $state<number | null>(null);
	phase = $state<Phase>('idle');
	time = $state(0);
	duration = $state(0);

	active = $derived(this.kind !== null);
	playing = $derived(this.phase === 'playing' || this.phase === 'loading');

	private el: HTMLAudioElement | null = null;
	private lastSave = 0;
	private savedAt = -1;

	private element(): HTMLAudioElement {
		if (this.el) return this.el;
		const el = new Audio();
		el.preload = 'auto';
		el.addEventListener('playing', () => (this.phase = 'playing'));
		el.addEventListener('waiting', () => {
			if (this.phase === 'playing') this.phase = 'loading';
		});
		el.addEventListener('pause', () => {
			if (this.kind && this.phase !== 'idle' && this.phase !== 'error') this.phase = 'paused';
			this.save(true);
		});
		el.addEventListener('timeupdate', () => {
			this.time = el.currentTime;
			if (Number.isFinite(el.duration)) this.duration = el.duration;
			if (Date.now() - this.lastSave > SAVE_EVERY) this.save(false);
		});
		el.addEventListener('ended', () => {
			this.save(true, true);
			this.phase = 'paused';
		});
		el.addEventListener('error', () => {
			if (this.kind) this.phase = 'error';
		});
		if (typeof window !== 'undefined') {
			window.addEventListener(SOITTO, (e) => {
				if ((e as CustomEvent).detail !== 'radio' && this.kind) this.stop();
			});
		}
		this.el = el;
		return el;
	}

	private start(src: string, at = 0): void {
		const el = this.element();
		window.dispatchEvent(new CustomEvent(SOITTO, { detail: 'radio' }));
		this.phase = 'loading';
		this.time = at;
		el.src = src;
		if (at > 0) {
			const seek = () => {
				el.currentTime = at;
				el.removeEventListener('loadedmetadata', seek);
			};
			el.addEventListener('loadedmetadata', seek);
		}
		el.play().catch(() => {
			if (this.phase === 'loading') this.phase = 'paused';
		});
	}

	playLive(ch: GuideChannel): void {
		this.save(true);
		this.kind = 'live';
		this.title = ch.name;
		this.subtitle = ch.now ? [ch.now.artist, ch.now.title].filter(Boolean).join(' – ') : ch.genre;
		this.cover = null;
		this.channelId = ch.id;
		this.episodeId = null;
		this.duration = 0;
		// Aikaleima estää selainta käyttämästä välimuistista vanhaa virtaa.
		this.start(`/api/radio/kanavat/${ch.id}/kuuntele?t=${Date.now()}`);
	}

	/** Päivittää live-kanavan nyt soi -rivin oppaasta (soitin näyttää saman kuin opas). */
	nowPlaying(chs: GuideChannel[]): void {
		if (this.kind !== 'live') return;
		const ch = chs.find((c) => c.id === this.channelId);
		if (ch?.now) this.subtitle = [ch.now.artist, ch.now.title].filter(Boolean).join(' – ');
	}

	playEpisode(ep: Episode, pod: Podcast): void {
		if (!ep.ready) return;
		this.save(true);
		this.kind = 'podcast';
		this.title = ep.title;
		this.subtitle = pod.title;
		this.cover = pod.hasCover ? `/api/radio/podcastit/${pod.id}/kansi` : null;
		this.channelId = null;
		this.episodeId = ep.id;
		this.duration = ep.duration || 0;
		this.savedAt = -1;
		// Kuunneltu loppuun: alusta; muuten jatketaan kohdasta.
		const at = ep.played || (ep.duration && ep.duration - ep.position < 30) ? 0 : ep.position;
		this.start(`/api/radio/jaksot/${ep.id}/aani`, at);
	}

	toggle(): void {
		const el = this.element();
		if (!this.kind) return;
		if (el.paused) {
			if (this.kind === 'live') {
				// Suoran lähetyksen tauko katkaisee virran: jatketaan nykyhetkestä.
				this.start(`/api/radio/kanavat/${this.channelId}/kuuntele?t=${Date.now()}`);
				return;
			}
			window.dispatchEvent(new CustomEvent(SOITTO, { detail: 'radio' }));
			el.play().catch(() => {});
		} else {
			el.pause();
			// Live: vapautetaan Radiopajan kuuntelijapaikka heti.
			if (this.kind === 'live') {
				el.removeAttribute('src');
				el.load();
				this.phase = 'paused';
			}
		}
	}

	seek(seconds: number): void {
		if (this.kind !== 'podcast' || !this.el) return;
		this.el.currentTime = Math.max(0, Math.min(seconds, this.duration || seconds));
	}

	skip(delta: number): void {
		this.seek(this.time + delta);
	}

	stop(): void {
		this.save(true);
		if (this.el) {
			this.el.pause();
			this.el.removeAttribute('src');
			this.el.load();
		}
		this.kind = null;
		this.title = '';
		this.subtitle = '';
		this.cover = null;
		this.channelId = null;
		this.episodeId = null;
		this.phase = 'idle';
		this.time = 0;
		this.duration = 0;
	}

	private save(force: boolean, ended = false): void {
		if (this.kind !== 'podcast' || this.episodeId === null || !this.el) return;
		const pos = ended ? this.duration : this.el.currentTime;
		if (!Number.isFinite(pos) || pos <= 0) return;
		if (!force && Math.abs(pos - this.savedAt) < 5) return;
		this.lastSave = Date.now();
		this.savedAt = pos;
		const body: { position: number; duration: number; played?: boolean } = { position: pos, duration: this.duration || 0 };
		if (ended) body.played = true;
		api('PUT', `/api/radio/jaksot/${this.episodeId}/kohta`, body, { keepalive: true }).catch(() => {});
	}
}

export const radiopaja = new RadiopajaSoitin();
