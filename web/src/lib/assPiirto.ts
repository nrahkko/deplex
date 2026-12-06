/**
 * 0.17.0: ASS/SSA-tekstitysten piirto selaimessa (JASSUB, libass WebAssemblynä), kuten Jellyfinin omassa
 * selainsovelluksessa. Ennen tätä ASS poltettiin kuvaan, mikä pakotti koko videon muunnoksen palvelimella: 4K HEVC
 * + animen ASS-tekstitys jumitti (palaute 6.12.2026).
 *
 * Kirjasto (~2 Mt) ladataan vasta, kun ASS-raita valitaan. Jos piirto ei käynnisty (vanha selain, ei WebAssemblyä),
 * kutsuja palaa raidan WebVTT-versioon. Fontit: tiedoston upotetut fontit ja kirjaston oma oletusfontti; koneen
 * paikallisia fontteja ei kysytä (selain pyytäisi lupaa) eikä fontteja haeta verkosta.
 */
import type JASSUB from 'jassub';

export interface AssPiirto {
	/** Piirrettävä raita (`null` = ei mitään). Palauttaa `false`, jos piirto ei käynnistynyt. */
	vaihda(url: string | null, fontit: string[]): Promise<boolean>;
	/** Ajoitus millisekunteina, positiivinen = teksti myöhemmin (sama kuin WebVTT:n `siirto`). */
	siirto(ms: number): void;
	poista(): void;
}

/** Käynnistyksen aikaraja; sillä välin näytetään raidan WebVTT-versio. */
const KAYNNISTYS_MS = 10_000;

const absoluuttinen = (u: string): string => new URL(u, location.href).href;

export function luoAssPiirto(video: HTMLVideoElement): AssPiirto {
	let nykyinen: JASSUB | null = null;
	let url: string | null = null;
	let offset = 0;
	let vuoro = 0;

	async function lopeta(): Promise<void> {
		const v = nykyinen;
		nykyinen = null;
		url = null;
		if (v) await v.destroy().catch(() => {});
	}

	return {
		async vaihda(uusi, fontit) {
			if (uusi === url && nykyinen) return true;
			const oma = ++vuoro;
			await lopeta();
			if (!uusi) return true;
			try {
				const { default: Jassub } = await import('jassub');
				if (oma !== vuoro) return true;
				const j = new Jassub({
					video,
					subUrl: absoluuttinen(uusi),
					fonts: fontit.map(absoluuttinen),
					queryFonts: false,
					timeOffset: -offset / 1000
				});
				nykyinen = j;
				url = uusi;
				// Kirjasto ei aina ilmoita latausvirheestä (esim. WebAssembly estetty), vaan jää odottamaan: aikaraja.
				await Promise.race([
					j.ready,
					new Promise((_, hylkaa) => setTimeout(() => hylkaa(new Error('ASS-piirto ei käynnistynyt ajoissa')), KAYNNISTYS_MS))
				]);
				if (oma !== vuoro) return true;
				return true;
			} catch (e) {
				console.warn('ASS-tekstityksen piirto ei käynnistynyt, käytetään WebVTT:tä', e);
				if (oma === vuoro) await lopeta();
				// Keskeneräinen käynnistys voi jättää piirtoalustan videon viereen.
				video.parentElement?.querySelectorAll('canvas.JASSUB').forEach((c) => c.remove());
				return false;
			}
		},
		siirto(ms) {
			offset = ms;
			if (nykyinen) {
				nykyinen.timeOffset = -ms / 1000;
				nykyinen.resize(true).catch(() => {});
			}
		},
		poista() {
			vuoro++;
			void lopeta();
		}
	};
}
