// beta.50: "Lataa tiedostona" (päätös 8.11.2026). Ydin antaa allekirjoitetun osoitteen alkuperäiseen tiedostoon
// ja palvelin lisää vastaukseen `Content-Disposition: attachment`, joten selain tallentaa tiedoston sen sijaan
// että soittaisi sen. iPhonessa tiedosto päätyy Tiedostot-sovellukseen (Lataukset), josta sen voi avata VLC:llä.

import { get } from './api';

export interface LatausTiedot {
	url: string;
	fileName: string;
	bytes?: number | null;
	container?: string | null;
}

/** Pyytää osoitteen ja käynnistää latauksen. Heittää virheen, jos ydin kieltäytyy. */
export async function lataaTiedostona(itemId: string): Promise<LatausTiedot> {
	const tiedot = await get<LatausTiedot>(`/api/items/${itemId}/lataus`);
	// Navigointi liitteeseen ei jätä sivua: selain näyttää latauksen.
	window.location.assign(tiedot.url);
	return tiedot;
}
