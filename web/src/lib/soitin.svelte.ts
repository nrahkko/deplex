// Mediasoittimen profiiliasetukset (beta.33, päätös 2.11.2026: Asetukset → Mediasoitin).
// Haetaan kerran profiilia kohden; tallennus päivittää tilan. Kielet viedään ytimessä myös Jellyfinille.
import { get, put } from './api';
import type { SubtitleSize } from './types';

export interface PlayerPrefs {
	/** beta.43.4: ensimmäinen ääniraidan kieli (oletus 'fin'); 'orig' = tiedoston oletus. Vanha ydin: null = tiedoston oletus. */
	audioLanguage: string | null;
	/** beta.43.4: toinen kieli (oletus 'eng'); 'none' = ei toista kieltä. Puuttuu vanhalta ytimeltä. */
	audioLanguage2?: string;
	subtitleLanguage: string;
	subtitleMode: 'smart' | 'always' | 'forced' | 'off';
	autoplayNext: boolean;
	nextCountdown: number;
	subtitleBackground: 'none' | 'shadow' | 'box';
	subtitleColor: 'white' | 'yellow';
	/** beta.42: tekstityksen nosto ylöspäin, prosenttia videon korkeudesta (0, 8, 16, 24). Vanha ydin ei lähetä sitä. */
	subtitleLift?: number;
	subtitleSize: SubtitleSize;
	/** beta.46: mainoskatkot ja alkutunnukset: ask = Ohita-painike, skip = ohitetaan itsestään, off. Vanha ydin ei lähetä. */
	skipAds?: Ohitus;
	skipIntros?: Ohitus;
	/** beta.48: alkuteema ('oletus', 'pois', 'valmis', 'satunnainen', 'video:<id>') ja tiedotekortit. Vanha ydin ei lähetä. */
	alkuteema?: string;
	tiedotteet?: boolean;
	options: {
		languages: string[];
		countdowns: number[];
		lifts?: number[];
		skips?: Ohitus[];
		/** beta.48: profiilille sallitut omat videot ja ylläpitäjän oletus tälle profiilityypille. */
		alkuteemat?: { id: string; nimi: string; kesto: number }[];
		alkuteemaOletus?: string;
	};
}

export type Ohitus = 'ask' | 'skip' | 'off';

export type PlayerPrefsInput = Omit<PlayerPrefs, 'subtitleSize' | 'options'>;

class SoitinStore {
	prefs = $state<PlayerPrefs | null>(null);
	private profile: string | null = null;
	private loading: Promise<void> | null = null;

	/** Lataa aktiivisen profiilin asetukset (uudelleen vain, jos profiili vaihtui tai `force`). */
	load(profileId: string | null, force = false): Promise<void> {
		if (!profileId) {
			this.prefs = null;
			this.profile = null;
			return Promise.resolve();
		}
		if (!force && this.profile === profileId && (this.prefs || this.loading)) return this.loading ?? Promise.resolve();
		this.profile = profileId;
		this.loading = get<PlayerPrefs>('/api/me/soitin')
			.then((p) => {
				if (this.profile === profileId) this.prefs = p;
			})
			.catch(() => {
				// Oletukset käyttöön, jos ydin on vanhempi tai ei vastaa.
			})
			.finally(() => (this.loading = null));
		return this.loading;
	}

	async save(input: PlayerPrefsInput): Promise<void> {
		this.prefs = await put<PlayerPrefs>('/api/me/soitin', input);
	}

	/** Seuraavan jakson laskuri sekunteina (oletus 15). */
	get countdown(): number {
		return this.prefs?.nextCountdown ?? 15;
	}

	/** Tekstityksen nosto prosentteina (oletus 0 = selaimen oma paikka). */
	get lift(): number {
		return this.prefs?.subtitleLift ?? 0;
	}

	get skipAds(): Ohitus {
		return this.prefs?.skipAds ?? 'ask';
	}

	get skipIntros(): Ohitus {
		return this.prefs?.skipIntros ?? 'ask';
	}

	get autoplay(): boolean {
		return this.prefs?.autoplayNext ?? true;
	}
}

export const soitin = new SoitinStore();
