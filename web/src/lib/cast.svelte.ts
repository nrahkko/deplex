import { api, ApiError, post } from './api';
import { session } from './session.svelte';
import type { CastDeviceStatus } from './types';

/**
 * beta.26: julkisen osoitteen tunniste osoitepalvelulta. Kun puhelimessa on mesh päällä,
 * ydin ei näe, missä puhelin on; osoitepalvelu (erillinen palvelin internetissä) näkee ja allekirjoittaa sen.
 * Tunniste kelpaa ytimelle 5 minuuttia; täällä sitä käytetään 4 minuuttia. Jos palvelu ei vastaa
 * kolmessa sekunnissa, lista haetaan ilman tunnistetta (kuten ennen).
 */
const TUNNISTE_MS = 4 * 60_000;
let tunniste: { arvo: string; haettu: number } | null = null;
let haku: Promise<string | null> | null = null;

async function osoitetunniste(): Promise<string | null> {
	const url = session.osoitepalvelu;
	if (!url) return null;
	if (tunniste && Date.now() - tunniste.haettu < TUNNISTE_MS) return tunniste.arvo;
	haku ??= (async () => {
		const ohi = new AbortController();
		const ajastin = setTimeout(() => ohi.abort(), 3000);
		try {
			const res = await fetch(url, { cache: 'no-store', credentials: 'omit', mode: 'cors', signal: ohi.signal });
			const js = res.ok ? await res.json() : null;
			const arvo = js && typeof js.tunniste === 'string' ? (js.tunniste as string) : null;
			tunniste = arvo ? { arvo, haettu: Date.now() } : null;
			return arvo;
		} catch {
			return null;
		} finally {
			clearTimeout(ajastin);
			haku = null;
		}
	})();
	return haku;
}

async function osoiteOtsake(): Promise<Record<string, string>> {
	const t = await osoitetunniste();
	return t ? { 'X-Media-Osoite': t } : {};
}

/**
 * Televisiot (Cast). Ydin ohjaa televisiota; selain vain pyytää ja näyttää tilan.
 *
 * Tila haetaan harvakseltaan (minuutin välein), jotta toisella laitteella aloitettu
 * toisto näkyy myös täällä. Kun televisiossa on toisto, tila päivittyy kolmen
 * sekunnin välein, ja kaukosäätimen sijainti lasketaan välissä paikallisesti.
 */
class Cast {
	devices = $state<CastDeviceStatus[]>([]);
	/** Onko televisioita määritetty lainkaan (null = ei vielä tiedossa). */
	configured = $state<boolean | null>(null);
	/** beta.23: tilillä on Media TV -sovellus, vaikka se ei juuri nyt ole auki (C3: kehotus avata). */
	tvHint = $state(false);
	busy = $state(false);
	error = $state<string | null>(null);
	/** Paikallinen kello sijainnin laskemiseen tilakyselyjen välissä. */
	tick = $state(Date.now());

	private timer: ReturnType<typeof setTimeout> | undefined;
	private clock: ReturnType<typeof setInterval> | undefined;
	private fetchedAt = 0;
	private running = false;

	/** Laite, jossa on toisto (ensisijaisesti oma). */
	active = $derived(
		this.devices.find((d) => d.session?.mine) ?? this.devices.find((d) => d.session) ?? null
	);

	position = $derived.by(() => {
		const s = this.active?.session;
		if (!s) return 0;
		const drift = s.playerState === 'PLAYING' ? (this.tick - this.fetchedAt) / 1000 : 0;
		const p = s.position + Math.max(0, drift);
		return s.duration ? Math.min(p, s.duration) : p;
	});

	start(): void {
		if (this.running) return;
		this.running = true;
		this.clock = setInterval(() => (this.tick = Date.now()), 1000);
		this.refresh();
	}

	stopPolling(): void {
		this.running = false;
		clearTimeout(this.timer);
		clearInterval(this.clock);
		this.devices = [];
		this.configured = null;
		this.tvHint = false;
	}

	private schedule(): void {
		clearTimeout(this.timer);
		if (!this.running || this.configured === false) return;
		const ms = this.active ? 3000 : 60_000;
		this.timer = setTimeout(() => this.refresh(), ms);
	}

	async refresh(probe = false): Promise<void> {
		try {
			// Osoitepalvelulle vain, kun tilillä on Media-televisio tai lista avataan: muut eivät
			// ota yhteyttä mesh-palvelimeen lainkaan.
			const headers = probe || this.tvHint ? await osoiteOtsake() : {};
			const r = await api<{ devices: CastDeviceStatus[]; tvHint?: boolean }>('GET', `/api/cast/devices${probe ? '?probe=true' : ''}`, undefined, {
				headers
			});
			this.devices = r.devices;
			this.tvHint = !!r.tvHint;
			this.configured = r.devices.length > 0 || this.tvHint;
			this.fetchedAt = Date.now();
			this.tick = this.fetchedAt;
		} catch {
			/* seuraava yritys ajastuksella */
		}
		this.schedule();
	}

	private apply(d: CastDeviceStatus): void {
		const i = this.devices.findIndex((x) => x.id === d.id);
		if (i >= 0) this.devices[i] = d;
		else this.devices.push(d);
		this.fetchedAt = Date.now();
		this.tick = this.fetchedAt;
		this.schedule();
	}

	async play(device: string, body: Record<string, unknown>): Promise<boolean> {
		this.busy = true;
		this.error = null;
		try {
			const d = await api<CastDeviceStatus>('POST', `/api/cast/${device}/play`, body, { headers: await osoiteOtsake() });
			this.apply(d);
			return true;
		} catch (e) {
			// beta.55: Media-television lupakysely: hylätty, ei vastausta tai toinen pyyntö odottaa.
			const msg = e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : '';
			this.error =
				msg === 'televisiossa hylättiin'
					? 'declined'
					: msg === 'televisiossa ei vastattu'
						? 'noAnswer'
						: e instanceof ApiError && e.status === 409
							? 'pendingOther'
							: 'failed';
			return false;
		} finally {
			this.busy = false;
		}
	}

	/** Sallittu kaukosäätimen toiminto (Media TV: ytimen kertomat, vanha sovellus vain lopetus; Chromecast: kaikki). */
	can(action: string, d: CastDeviceStatus | null = this.active): boolean {
		return !d?.controls || d.controls.includes(action);
	}

	async control(action: 'play' | 'pause' | 'seek' | 'stop' | 'volume' | 'mute' | 'subtitle' | 'audio', value?: number): Promise<void> {
		const d = this.active;
		if (!d) return;
		try {
			const r = await post<CastDeviceStatus>(`/api/cast/${d.id}/control`, { action, value });
			this.apply(r);
		} catch {
			this.refresh();
		}
	}
}

export const cast = new Cast();
