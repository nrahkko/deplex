/** Mitä tämä selain osaa toistaa. Ydin muodostaa tästä Jellyfinin laiteprofiilin. */
export interface Caps {
	hevc: boolean;
	av1: boolean;
	vp9: boolean;
	mkv: boolean;
	webm: boolean;
	ac3: boolean;
	eac3: boolean;
	opus: boolean;
	flac: boolean;
	hlsNative: boolean;
}

let cached: Caps | null = null;

export function detectCaps(): Caps {
	if (cached) return cached;
	const v = document.createElement('video');
	const ms = (type: string) => {
		try {
			return typeof MediaSource !== 'undefined' && MediaSource.isTypeSupported(type);
		} catch {
			return false;
		}
	};
	const can = (type: string) => v.canPlayType(type) !== '' || ms(type);
	// Selaimet eivät kerro Matroskasta luotettavasti; Chromium ja Firefox toistavat sen.
	const ua = navigator.userAgent;
	const isSafari = /^((?!chrome|android|crios|fxios).)*safari/i.test(ua);
	const mkv = !isSafari && (v.canPlayType('video/x-matroska') !== '' || /chrome|chromium|firefox|edg\//i.test(ua));
	cached = {
		hevc: can('video/mp4; codecs="hvc1.1.6.L120.90"') || can('video/mp4; codecs="hev1.1.6.L120.90"'),
		av1: can('video/mp4; codecs="av01.0.08M.08"'),
		vp9: can('video/webm; codecs="vp9"') || can('video/mp4; codecs="vp09.00.10.08"'),
		mkv,
		webm: can('video/webm; codecs="vp9, opus"') || can('video/webm; codecs="vp8, vorbis"'),
		ac3: can('audio/mp4; codecs="ac-3"'),
		eac3: can('audio/mp4; codecs="ec-3"'),
		opus: can('audio/webm; codecs="opus"') || can('audio/mp4; codecs="opus"'),
		flac: can('audio/flac') || can('audio/mp4; codecs="flac"'),
		hlsNative: v.canPlayType('application/vnd.apple.mpegurl') !== ''
	};
	return cached;
}

/** beta.69 (vikailmoitus 93a14056): äänikoodekit, jotka selain ilmoitti osaavansa mutta joista ei käytännössä
 *  tullut ääntä. Pidetään tämän sivulatauksen ajan; seuraavat toistot pyytävät niille muunnoksen. */
const toimimattomat = new Set<keyof Caps>();

/** Jellyfinin koodekkinimi → kyky laiteprofiilissa. AAC ja MP3 ovat aina profiilissa, eikä niitä voi poistaa. */
const AANIKYKY = new Map<string, keyof Caps>([
	['ac3', 'ac3'],
	['eac3', 'eac3'],
	['opus', 'opus'],
	['flac', 'flac']
]);

/** Merkitsee äänikoodekin toimimattomaksi. Palauttaa false, jos koodekkia ei voi poistaa laiteprofiilista
 *  (silloin soitin pyytää koko toiston muunnoksen). */
export function merkitseToimimaton(codec: string | null | undefined): boolean {
	const kyky = codec ? AANIKYKY.get(codec.toLowerCase()) : undefined;
	if (!kyky) return false;
	toimimattomat.add(kyky);
	return true;
}

/** Toistoon lähetettävät kyvyt: tunnistetut kyvyt ilman koodekkeja, jotka eivät toimineet. */
export function toistoCaps(): Caps {
	const c: Caps = { ...detectCaps() };
	for (const k of toimimattomat) c[k] = false;
	return c;
}
