// Tekstitysten haku ja lisäys (beta.39, päätös 4.11.2026): sama ikkuna kohdesivulta ja soittimen valikosta.
// Ikkuna asetetaan asetteluun kerran (TekstitysIkkuna.svelte) ja avataan `openTekstitys(...)`-kutsulla.

import { get } from './api';

export interface Lisatty {
	id: string;
	language: string;
	hearingImpaired: boolean;
	source: 'opensubtitles' | 'tiedosto' | 'automaatti';
	release: string | null;
	addedBy: string;
	mine: boolean;
	canDelete: boolean;
	createdAt: string | null;
	/** false = Jellyfin ei ole vielä näyttänyt raitaa */
	ready: boolean;
}

export interface TekstitysTila {
	enabled: boolean;
	canAdd: boolean;
	languages?: string[];
	added?: Lisatty[];
	quota?: { profileLeft: number; serverLeft: number };
}

export interface Tulos {
	id: string;
	language: string;
	release: string;
	hearingImpaired: boolean;
	trusted: boolean;
	downloads: number;
	rating: number;
	fps: number | null;
	/** beta.40: tekstitys on tehty juuri tälle tiedostolle (tiedoston tiiviste täsmää). */
	fileMatch?: boolean;
	title: string | null;
	year: number | null;
}

/** Haun vastaus: tulokset ja elokuvan/jakson tiedoston nimi (beta.41; null jos Jellyfin ei kerro sitä). */
export interface HakuVastaus {
	results: Tulos[];
	fileName?: string | null;
}

/** Julkaisunimen pala: `sama` = sana löytyy myös tiedoston nimestä. */
export interface NimiOsa {
	teksti: string;
	sama: boolean;
}

const SANA = /[\p{L}\p{N}]+/gu;
const PAATE = /\.(mkv|mp4|m4v|avi|mov|wmv|ts|m2ts|mpg|mpeg|webm)$/i;

/**
 * Jakaa tekstityksen julkaisunimen sanoihin ja välimerkkeihin ja merkitsee ne sanat, jotka ovat myös tiedoston
 * nimessä (kirjainkoolla ei väliä; yhden merkin sanoja ei merkitä). Näin esim. `1080p`, `BluRay` ja julkaisuryhmä
 * erottuvat, ja käyttäjä näkee yhdellä silmäyksellä, mikä tekstitys on lähimpänä hänen tiedostoaan.
 * Teksti säilyy palasina ennallaan: osien `teksti`-kentät yhdistämällä saa alkuperäisen nimen.
 */
export function vertaaNimia(tiedosto: string | null | undefined, julkaisu: string): NimiOsa[] {
	if (!julkaisu) return [];
	if (!tiedosto) return [{ teksti: julkaisu, sama: false }];
	const omat = new Set(tiedosto.replace(PAATE, '').toLowerCase().match(SANA) ?? []);
	const osat: NimiOsa[] = [];
	let loppu = 0;
	for (const m of julkaisu.matchAll(SANA)) {
		const alku = m.index ?? 0;
		if (alku > loppu) osat.push({ teksti: julkaisu.slice(loppu, alku), sama: false });
		osat.push({ teksti: m[0], sama: m[0].length > 1 && omat.has(m[0].toLowerCase()) });
		loppu = alku + m[0].length;
	}
	if (loppu < julkaisu.length) osat.push({ teksti: julkaisu.slice(loppu), sama: false });
	return osat;
}

export interface Muutos {
	language: string;
	action: 'added' | 'removed';
}

interface Tila {
	isOpen: boolean;
	itemId: string;
	/** Kohteen nimi ikkunan otsikkoon */
	title: string;
	/** Hakukielen oletus (kolmikirjaiminen koodi) */
	language: string;
	/** Kutsutaan ikkunan sulkeuduttua, jos tekstityksiä lisättiin tai poistettiin. */
	onClose?: (changes: Muutos[]) => void;
}

export const tekstitys = $state<Tila>({ isOpen: false, itemId: '', title: '', language: 'fin' });

export function openTekstitys(itemId: string, title: string, language = 'fin', onClose?: (changes: Muutos[]) => void): void {
	tekstitys.itemId = itemId;
	tekstitys.title = title;
	tekstitys.language = language;
	tekstitys.onClose = onClose;
	tekstitys.isOpen = true;
}

export function closeTekstitys(): void {
	tekstitys.isOpen = false;
}

/** Onko ominaisuus käytössä ja saako tämä profiili lisätä. Virhe = ei (nappia ei näytetä). */
export async function loadTekstitysTila(itemId: string): Promise<TekstitysTila> {
	try {
		return await get<TekstitysTila>(`/api/items/${itemId}/tekstitykset`);
	} catch {
		return { enabled: false, canAdd: false };
	}
}
