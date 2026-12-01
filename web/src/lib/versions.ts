import { t } from './i18n';
import type { Version } from './types';

/** Versiovalinnan nimi: kieli · laatu (HDR) · osa · näyte. Esim. "Suomeksi puhuttu · 1080p". */
export function versionLabel(v: Version): string {
	const parts: string[] = [];
	if (v.language) {
		const lang = v.dub ? (t.item.dubbed[v.language] ?? t.item.languages[v.language] ?? v.language.toUpperCase()) : (t.item.languages[v.language] ?? v.language.toUpperCase());
		parts.push(lang);
	}
	parts.push(v.quality ? `${v.quality}${v.hdr ? ' HDR' : ''}` : t.item.unknownQuality);
	if (v.part) parts.push(t.item.part(v.part));
	if (v.sample) parts.push(t.item.sample);
	return parts.join(' · ');
}
