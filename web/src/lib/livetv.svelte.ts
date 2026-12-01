import { get } from './api';
import type { LiveStatus, Program } from './types';

/** Suoran TV:n saatavuus aktiiviselle profiilille (haetaan profiilin vaihtuessa). */
class LiveTv {
	enabled = $state(false);
	canManage = $state(false);
	loadedFor: string | null = null;

	async load(profileId: string): Promise<void> {
		if (this.loadedFor === profileId) return;
		this.loadedFor = profileId;
		try {
			const s = await get<LiveStatus>('/api/livetv/status');
			this.enabled = s.enabled;
			this.canManage = s.canManage;
			this.virheita = 0;
		} catch {
			this.enabled = false;
			this.canManage = false;
			// B15 (beta.43.6): viive ennen uutta yritystä (ks. catalog.svelte.ts).
			this.virheita += 1;
			const viive = Math.min(30_000, 1000 * 2 ** (this.virheita - 1));
			setTimeout(() => {
				if (this.loadedFor === profileId && !this.enabled) this.loadedFor = null;
			}, viive);
		}
	}

	private virheita = 0;

	reset(): void {
		this.virheita = 0;
		this.enabled = false;
		this.canManage = false;
		this.loadedFor = null;
	}
}

export const livetv = new LiveTv();

/** Ohjelman edistyminen 0–1 annettuna hetkenä. */
export function progressOf(p: Program | null | undefined, now: number): number {
	if (!p) return 0;
	const s = Date.parse(p.start);
	const e = Date.parse(p.end);
	if (!(e > s)) return 0;
	return Math.min(1, Math.max(0, (now - s) / (e - s)));
}

export function isOnAir(p: Program, now: number): boolean {
	return Date.parse(p.start) <= now && Date.parse(p.end) > now;
}

/** Kanavan lyhyt tunnus merkkiin: "Yle TV1" → "TV1", "Yle Teema & Fem" → "Teema". */
export function channelMark(name: string): string {
	const n = name.replace(/^yle\s+/i, '').replace(/\s*&.*$/, '').trim();
	return n.length > 8 ? n.slice(0, 7) + '…' : n;
}
