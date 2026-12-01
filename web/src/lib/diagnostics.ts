// Vikailmoituksen tekniset tiedot (beta.12): viimeisimmät virheet ja soittimen tapahtumat.
// Pidetään vain muistissa ja lähetetään vain, jos käyttäjä tekee ilmoituksen ja liittää
// tekniset tiedot. Ei kyselyparametreja eikä lomakkeiden sisältöä. beta.43.1: striimin allekirjoitus on
// polussa (/stream/v1.<tiedot>.<mac>/…), joten se peitetään kaikesta, mitä tänne kirjataan.

export type DiagKind = 'api' | 'verkko' | 'virhe' | 'lupaus' | 'soitin';

export interface DiagEntry {
	at: string;
	kind: DiagKind;
	text: string;
}

const MAX_ENTRIES = 25;
const MAX_TEXT = 300;
const entries: DiagEntry[] = [];
let installed = false;

/** Polku ilman kyselyä ja ankkuria; ulkoisista osoitteista vain palvelin. */
export function shortPath(url: string | null | undefined): string {
	if (!url) return '';
	try {
		const u = new URL(url, location.origin);
		return u.origin === location.origin ? maskStream(u.pathname) : u.host;
	} catch {
		return maskStream(String(url).split(/[?#]/)[0]).slice(0, 120);
	}
}

/** Striimin allekirjoitettu osa pois polusta tai tekstistä. */
export function maskStream(text: string): string {
	return text.replace(/\/stream\/v1\.[^/\s"')]+/g, '/stream/…');
}

export function note(kind: DiagKind, text: string): void {
	entries.push({ at: new Date().toISOString(), kind, text: maskStream(String(text)).slice(0, MAX_TEXT) });
	if (entries.length > MAX_ENTRIES) entries.splice(0, entries.length - MAX_ENTRIES);
}

export function recent(): DiagEntry[] {
	return entries.slice();
}

function describe(reason: unknown): string {
	if (reason instanceof Error) return `${reason.name}: ${reason.message}`;
	try {
		return typeof reason === 'string' ? reason : JSON.stringify(reason);
	} catch {
		return String(reason);
	}
}

/** Selaimen omat virheet talteen. Palauttaa poistofunktion. */
export function installDiagnostics(): () => void {
	if (installed) return () => {};
	installed = true;
	const onError = (e: ErrorEvent) => {
		const where = e.filename ? ` (${shortPath(e.filename)}:${e.lineno}:${e.colno})` : '';
		note('virhe', `${e.message}${where}`);
	};
	const onRejection = (e: PromiseRejectionEvent) => note('lupaus', describe(e.reason));
	const onOffline = () => note('verkko', 'yhteys katkesi (offline)');
	const onOnline = () => note('verkko', 'yhteys palasi (online)');
	window.addEventListener('error', onError);
	window.addEventListener('unhandledrejection', onRejection);
	window.addEventListener('offline', onOffline);
	window.addEventListener('online', onOnline);
	return () => {
		installed = false;
		window.removeEventListener('error', onError);
		window.removeEventListener('unhandledrejection', onRejection);
		window.removeEventListener('offline', onOffline);
		window.removeEventListener('online', onOnline);
	};
}

// ------------------------------------------------------------------ soittimen mittarit (beta.13)

/**
 * Puskurointikatkot toiston aikana: montako kertaa video jäi lataamaan ja kuinka kauan.
 * Ensimmäistä latausta ennen toistoa ei lasketa. "Pätkii"-ilmoituksen tärkein luku.
 */
export class StallMeter {
	private started = false;
	private since: number | null = null;
	count = 0;
	totalMs = 0;
	longestMs = 0;

	/** `playing`: toisto käynnissä (myös katkon jälkeen). */
	playing(): void {
		this.started = true;
		this.resumed();
	}

	/** `waiting`: video jäi odottamaan dataa. */
	waiting(): void {
		if (!this.started || this.since !== null) return;
		this.since = performance.now();
		this.count += 1;
	}

	/** `canplay` / `playing`: data riittää taas. */
	resumed(): void {
		if (this.since === null) return;
		const ms = performance.now() - this.since;
		this.totalMs += ms;
		this.longestMs = Math.max(this.longestMs, ms);
		this.since = null;
	}

	summary(): Record<string, number> {
		const open = this.since === null ? 0 : performance.now() - this.since;
		return {
			katkoja: this.count,
			katkot_yht_s: Math.round((this.totalMs + open) / 100) / 10,
			pisin_katko_s: Math.round(Math.max(this.longestMs, open) / 100) / 10
		};
	}
}

interface HlsLike {
	bandwidthEstimate?: number;
	currentLevel?: number;
	levels?: { bitrate?: number; width?: number; height?: number }[];
}

/** Toiston laatu: pudonneet kuvat (nykiminen), kaistanarvio ja valittu taso (pätkiminen, epätarkkuus). */
export function playbackQuality(video: HTMLVideoElement | undefined | null, hls: HlsLike | null | undefined): Record<string, unknown> {
	const out: Record<string, unknown> = {};
	const q = video?.getVideoPlaybackQuality?.();
	if (q) {
		out.pudonneet_kuvat = q.droppedVideoFrames;
		out.kuvia = q.totalVideoFrames;
	}
	// beta.43.5 (vikailmoitus "Sound missing" 7.11.2026): äänen tila. Palvelimen päässä ääni oli kunnossa, mutta
	// ilmoituksesta ei voinut nähdä, oliko soitin mykistetty. Chromium kertoo myös puretun äänen määrän:
	// > 0 = selain sai ja purki äänen (vika lähdössä tai mykistyksessä), 0 toiston aikana = ääntä ei tullut.
	if (video) {
		out.mykistetty = video.muted;
		out.aanenvoimakkuus_pros = Math.round(video.volume * 100);
		const purettu = (video as HTMLVideoElement & { webkitAudioDecodedByteCount?: number }).webkitAudioDecodedByteCount;
		if (typeof purettu === 'number') out.aani_purettu_kt = Math.round(purettu / 1024);
	}
	if (hls) {
		if (typeof hls.bandwidthEstimate === 'number' && isFinite(hls.bandwidthEstimate)) {
			out.kaista_arvio_kbps = Math.round(hls.bandwidthEstimate / 1000);
		}
		const lvl = typeof hls.currentLevel === 'number' && hls.currentLevel >= 0 ? hls.levels?.[hls.currentLevel] : undefined;
		if (lvl?.bitrate) out.taso_kbps = Math.round(lvl.bitrate / 1000);
	}
	return out;
}

/** Laitteen ja yhteyden tiedot: näytön HDR, värisyvyys ja selaimen arvio yhteydestä (Chrome). */
export function deviceInfo(): Record<string, unknown> {
	const out: Record<string, unknown> = {
		varisyvyys: screen.colorDepth,
		hdr_naytto: typeof matchMedia === 'function' ? matchMedia('(dynamic-range: high)').matches : undefined
	};
	const c = (navigator as Navigator & { connection?: { effectiveType?: string; downlink?: number; rtt?: number; type?: string } })
		.connection;
	if (c) {
		out.yhteys = { tyyppi: c.type, arvio: c.effectiveType, kaista_mbps: c.downlink, viive_ms: c.rtt };
	}
	return out;
}
