// 0.40.0: työpöytäsovelluksen ilmoitus valmistuneesta tallenteesta. Sivu kysyy tallenteet muutaman minuutin välein
// (myös ikkunan ollessa ilmoitusalueella) ja kertoo uudet valmistuneet sovellukselle, joka näyttää työpöytäilmoituksen.
// Ensimmäisellä kerralla profiilin nykyiset tallenteet vain muistetaan, joten vanhoista ei ilmoiteta. Selaimessa ja
// vanhemmissa sovelluksissa ei käytössä. Käyttäjä voi kytkeä ilmoitukset pois (Asetukset → Tämä laite).
import { get } from './api';
import { t } from './i18n';
import { session } from './session.svelte';
import { ilmoitaTyopoydalle, jarjestelma } from './tyopoyta';
import type { Recording } from './types';

const VALI = 5 * 60 * 1000;
const AVAIN = 'deplex.tyopoyta.tallenteet.';

function muistetut(profiili: string): Set<string> | null {
	try {
		const s = localStorage.getItem(AVAIN + profiili);
		return s ? new Set(JSON.parse(s) as string[]) : null;
	} catch {
		return null;
	}
}

function muista(profiili: string, idt: Set<string>): void {
	try {
		localStorage.setItem(AVAIN + profiili, JSON.stringify([...idt].slice(-500)));
	} catch {
		/* ei tallennustilaa */
	}
}

async function tarkista(): Promise<void> {
	const profiili = session.me?.profile?.id;
	if (!profiili || session.status !== 'ready') return;
	let r: { items: Recording[] };
	try {
		r = await get<{ items: Recording[] }>('/api/livetv/recordings');
	} catch {
		return; // ei suoraa TV:tä tai ei yhteyttä
	}
	const valmiit = r.items.filter((i) => !i.inProgress);
	const vanhat = muistetut(profiili);
	const nyt = new Set(valmiit.map((i) => i.id));
	if (vanhat) {
		const uudet = valmiit.filter((i) => !vanhat.has(i.id)).slice(0, 3);
		for (const i of uudet) {
			const nimi = i.seriesName ? `${i.seriesName}: ${i.name}` : i.name;
			ilmoitaTyopoydalle(t.tyopoytaIlmoitus.tallenneValmis, i.channelName ? `${nimi} (${i.channelName})` : nimi);
		}
	}
	muista(profiili, nyt);
}

/** Käynnistää seurannan (vain työpöytäsovelluksessa). Palauttaa lopetusfunktion. */
export function seuraaTallenteita(): () => void {
	if (!jarjestelma()) return () => {};
	const alku = setTimeout(tarkista, 30_000);
	const vali = setInterval(tarkista, VALI);
	return () => {
		clearTimeout(alku);
		clearInterval(vali);
	};
}
