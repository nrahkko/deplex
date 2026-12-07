// 1.10 (päätös 6.12.2026: B): Kuvat Immichistä. Selain puhuu vain ytimelle (`/api/kuvat/…`).
import { dateLocale } from './i18n';
import type { Kuva } from './types';

export const kuvaUrl = (id: string, koko: 'pieni' | 'iso' = 'pieni') => `/api/kuvat/kuva/${id}?koko=${koko}`;
export const videoUrl = (id: string) => `/api/kuvat/video/${id}`;
export const henkiloKuvaUrl = (id: string) => `/api/kuvat/henkilot/${id}/kuva`;

/** Kuvan paikallinen hetki: UTC-aika + kuvaushetken aikavyöhykkeen siirto (Immichin aikajana). */
function paikallinen(k: Pick<Kuva, 'pvm' | 'siirto' | 'paikallinen'>): Date | null {
	if (k.paikallinen) {
		const d = new Date(k.paikallinen);
		return Number.isNaN(d.getTime()) ? null : d;
	}
	if (!k.pvm) return null;
	const d = new Date(k.pvm);
	if (Number.isNaN(d.getTime())) return null;
	return new Date(d.getTime() + (k.siirto ?? 0) * 3600_000);
}

/** Päivämäärä kuvan alle (esim. "la 5.12.2026 klo 10.00"). Aika näytetään kuvaushetken paikallisena aikana. */
export function kuvanAika(k: Pick<Kuva, 'pvm' | 'siirto' | 'paikallinen'>): string {
	const d = paikallinen(k);
	if (!d) return '';
	return d.toLocaleString(dateLocale, {
		weekday: 'short',
		day: 'numeric',
		month: 'numeric',
		year: 'numeric',
		hour: '2-digit',
		minute: '2-digit',
		timeZone: 'UTC'
	});
}

/** Kuukauden otsikko aikajanalle ("joulukuu 2026"). `kk` = VVVV-KK-01. */
export function kuukaudenNimi(kk: string): string {
	const d = new Date(`${kk}T12:00:00Z`);
	if (Number.isNaN(d.getTime())) return kk;
	const s = d.toLocaleDateString(dateLocale, { month: 'long', year: 'numeric', timeZone: 'UTC' });
	return s.charAt(0).toUpperCase() + s.slice(1);
}

/** Videon kesto (ms) muodossa m:ss. */
export function kesto(ms: number | null | undefined): string {
	if (!ms || ms < 0) return '';
	const s = Math.round(ms / 1000);
	return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}
