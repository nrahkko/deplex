import { dateLocale, t } from './i18n';

export const TICKS = 10_000_000;

export function ticksToSeconds(ticks: number | null | undefined): number {
	return ticks ? ticks / TICKS : 0;
}

/** Kesto ihmiselle: "1 t 52 min" tai "45 min". */
export function runtime(ticks: number | null | undefined): string | null {
	if (!ticks) return null;
	const minutes = Math.round(ticks / TICKS / 60);
	if (minutes < 1) return null;
	if (minutes < 60) return t.format.minutes(minutes);
	const h = Math.floor(minutes / 60);
	const m = minutes % 60;
	return m ? t.format.hoursMinutes(h, m) : t.format.hours(h);
}

/** Soittimen aika: 1:02:03 tai 2:03. */
export function clock(seconds: number): string {
	if (!Number.isFinite(seconds) || seconds < 0) seconds = 0;
	const s = Math.floor(seconds % 60);
	const m = Math.floor((seconds / 60) % 60);
	const h = Math.floor(seconds / 3600);
	const pad = (n: number) => String(n).padStart(2, '0');
	return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

export function remaining(ticks: number | null | undefined, positionTicks: number): string | null {
	if (!ticks) return null;
	const left = Math.max(0, Math.round((ticks - positionTicks) / TICKS / 60));
	return t.format.minutesLeft(left);
}

export function episodeCode(season: number | null, episode: number | null): string | null {
	if (episode == null) return null;
	return season != null ? `K${season} J${episode}` : `J${episode}`;
}

const LANGS: Record<string, string> = {
	fin: 'suomi',
	swe: 'ruotsi',
	eng: 'englanti',
	sme: 'pohjoissaame',
	smn: 'inarinsaame',
	sms: 'koltansaame',
	nor: 'norja',
	nob: 'norja',
	dan: 'tanska',
	deu: 'saksa',
	ger: 'saksa',
	fra: 'ranska',
	fre: 'ranska',
	spa: 'espanja',
	ita: 'italia',
	jpn: 'japani',
	rus: 'venäjä',
	est: 'viro',
	und: 'määrittelemätön'
};

export function language(code: string | null | undefined): string | null {
	if (!code) return null;
	return LANGS[code.toLowerCase()] ?? code;
}

/** Tiedoston koko: "4,2 Gt". */
export function bytes(n: number | null | undefined): string | null {
	if (!n) return null;
	const units = ['t', 'kt', 'Mt', 'Gt', 'Tt'];
	let i = 0;
	let v = n;
	while (v >= 1000 && i < units.length - 1) {
		v /= 1000;
		i++;
	}
	return `${v.toLocaleString(dateLocale, { maximumFractionDigits: 1 })} ${units[i]}`;
}
