// Tekstityksen korkeus (beta.42, pyyntö 4.11.2026: "joillakin laitteilla tekstitys jää aika alas" → profiiliasetus).
//
// Selaimen oma tekstityskerros (`<track>` + `::cue`) asettaa tekstin videon alareunaan, eikä CSS voi siirtää sitä
// pystysuunnassa. Siirto tehdään jokaisen tekstitysrivin (cue) omilla ominaisuuksilla: `snapToLines = false`
// tekee `line`-arvosta prosentin videon korkeudesta (ylhäältä lukien) ja `lineAlign = 'end'` kiinnittää rivin
// alareunan siihen, jolloin monirivinen teksti kasvaa ylöspäin. Mitattu Chromiumissa: oletuksena tekstin alareuna on
// noin 96,4 % videon korkeudesta; `line = 95 − nosto` antaa saman paikan kun nosto on 0.
// Nosto 0 = ei kosketa mihinkään (selaimen oletus säilyy, myös VTT-tiedoston omat sijoitusmääreet).

/** Videon korkeudesta prosentteina, mihin tekstin alareuna asetetaan, kun nosto on 0 (ks. yllä). */
const ALARAJA = 95;

const muutetut = new WeakSet<TextTrackCue>();
/**
 * Mikä nosto ja kuinka monelle riville on jo asetettu raidalla. Selain lisää rivit raitaan sitä mukaa kuin tiedosto
 * jäsentyy (ja live-lähetyksessä koko ajan), joten rivien määrän muuttuessa raita käydään läpi uudelleen.
 */
const sovellettu = new WeakMap<TextTrack, { nosto: number; n: number }>();

export function sovitaRivi(cue: TextTrackCue, nosto: number): void {
	if (typeof VTTCue === 'undefined' || !(cue instanceof VTTCue)) return;
	if (nosto > 0) {
		cue.snapToLines = false;
		cue.lineAlign = 'end';
		cue.line = ALARAJA - nosto;
		muutetut.add(cue);
	} else if (muutetut.has(cue)) {
		cue.snapToLines = true;
		cue.lineAlign = 'start';
		cue.line = 'auto';
		muutetut.delete(cue);
	}
}

/** Päivittää raidan rivit: kaikki kerralla, kun nosto tai rivien määrä on muuttunut; muuten vain aktiiviset. */
export function paivitaRaita(tt: TextTrack, nosto: number): void {
	const ennen = sovellettu.get(tt);
	if (nosto === 0 && !ennen) return;
	const n = tt.cues?.length ?? 0;
	if (n > 0 && (ennen?.nosto !== nosto || ennen.n !== n)) {
		for (const c of Array.from(tt.cues ?? [])) sovitaRivi(c, nosto);
		sovellettu.set(tt, { nosto, n });
	} else {
		for (const c of Array.from(tt.activeCues ?? [])) sovitaRivi(c, nosto);
	}
}

export interface Kiinnitys {
	/** Käy kaikki raidat läpi uudelleen (kutsutaan, kun nosto muuttuu tai raita latautuu). */
	paivita(): void;
	poista(): void;
}

/**
 * Seuraa videon tekstitysraitoja: uudet raidat (esim. hls.js:n lisäämät) ja jokainen rivin vaihtuminen
 * (`cuechange`) tarkistavat, että rivit ovat oikealla korkeudella. `annaNosto` luetaan joka kerta uudelleen.
 */
export function kiinnitaTekstitys(video: HTMLVideoElement, annaNosto: () => number): Kiinnitys {
	const raidat = new Map<TextTrack, () => void>();
	const kasittele = (tt: TextTrack): void => {
		if (raidat.has(tt)) return;
		const f = (): void => paivitaRaita(tt, annaNosto());
		tt.addEventListener('cuechange', f);
		raidat.set(tt, f);
		f();
	};
	const lisatty = (e: TrackEvent): void => {
		if (e.track) kasittele(e.track as TextTrack);
	};
	video.textTracks.addEventListener('addtrack', lisatty);
	const paivita = (): void => {
		for (const tt of Array.from(video.textTracks)) {
			kasittele(tt);
			paivitaRaita(tt, annaNosto());
		}
	};
	paivita();
	return {
		paivita,
		poista(): void {
			video.textTracks.removeEventListener('addtrack', lisatty);
			for (const [tt, f] of raidat) tt.removeEventListener('cuechange', f);
			raidat.clear();
		}
	};
}
