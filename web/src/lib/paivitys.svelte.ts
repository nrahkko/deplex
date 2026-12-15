// 0.31.0 (Niila 12.12.2026): päivitysilmoitus. Sovellus vertaa omaa versiotaan palvelimen versioon. Uudemmasta
// palvelimesta tulee ilmoitus, jossa näkyy, mitä välissä on lisätty, muutettu, korjattu ja poistettu. Päivitys on aina
// käyttäjän valinta ("Myöhemmin" piilottaa ilmoituksen kunnes tulee taas uudempi versio).
//
// - Työpöytäsovellus: Päivitä lataa ja asentaa saman version sovelluksen (desktop/src/paivitys.rs).
// - Selain ja Koti-valikon sovellus: sivu on vanhempi kuin palvelin (esim. pitkään auki ollut välilehti tai
//   välimuistista avattu) → Lataa uudelleen.
// - Puhelin-, TV- ja Sailfish-sovelluksilla on omat ilmoituksensa (samat julkaisutiedot palvelimelta).
import { get } from './api';
import { android } from './android';
import { komento, tyopoyta } from './tyopoyta';
import { session } from './session.svelte';

export interface Julkaisu {
	versio: string;
	paiva: string;
	yhteenveto: Record<string, string> | null;
	varoitukset: { kind: string; level: string; [kieli: string]: string }[];
	osiot: Record<string, string[]>;
}

const MYOHEMMIN = 'deplex.paivitys.myohemmin';

export function vertaa(a: string, b: string): number {
	const p = (s: string) => s.replace(/^v/, '').split('-')[0].split('.').map((x) => Number(x) || 0);
	const [x, y] = [p(a), p(b)];
	for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
	return 0;
}

function luettuOhitus(): string | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage.getItem(MYOHEMMIN);
	} catch {
		return null;
	}
}

class Paivitys {
	/** Ohitettu versio ("Myöhemmin"). Luetaan heti: näkymän piirron aikana tilaa ei saa muuttaa. */
	ohitettu = $state<string | null>(luettuOhitus());
	julkaisut = $state<Julkaisu[] | null>(null);
	vaihe = $state<string>('');

	/** Mikä tämä on: työpöytäsovellus, jonka voi päivittää, tai selaimen sivu. */
	get laji(): 'sovellus' | 'sivu' | 'flatpak' | null {
		if (android()) return null;
		const t = tyopoyta();
		// 0.40.0: Flatpak päivitetään Flatpakilla (ilmoitus kertoo miten).
		if (t) return t.paivitys ? 'sovellus' : t.flatpak ? 'flatpak' : null;
		return 'sivu';
	}

	/** Oma versio: työpöytäsovelluksen tai selainpaketin. */
	get oma(): string {
		return tyopoyta()?.versio ?? __DEPLEX_VERSION__;
	}

	/** Uusi versio, jos palvelin on uudempi eikä ilmoitusta ole ohitettu. */
	get uusi(): string | null {
		const palvelin = session.version;
		if (!palvelin || !this.laji || vertaa(palvelin, this.oma) <= 0) return null;
		if (this.ohitettu && vertaa(this.ohitettu, palvelin) >= 0) return null;
		return palvelin;
	}

	myohemmin(): void {
		const v = session.version;
		if (!v) return;
		this.ohitettu = v;
		try {
			localStorage.setItem(MYOHEMMIN, v);
		} catch {
			/* piilossa tämän avauksen ajan */
		}
	}

	async haeJulkaisut(): Promise<void> {
		const r = await get<{ julkaisut: Julkaisu[] }>(`/api/julkaisutiedot?alkaen=${encodeURIComponent(this.oma)}`);
		this.julkaisut = r.julkaisut;
	}

	/** Päivitä: työpöytäsovellus lataa ja asentaa; selain lataa sivun uudelleen. */
	async paivita(): Promise<void> {
		const v = this.uusi ?? session.version;
		if (!v) return;
		if (this.laji === 'sivu') {
			try {
				const r = await navigator.serviceWorker?.getRegistration();
				await r?.update();
			} catch {
				/* ei service workeria */
			}
			location.reload();
			return;
		}
		this.vaihe = 'ladataan';
		const seuraa = setInterval(async () => {
			try {
				this.vaihe = (await komento<string>('paivitys_tila')) || this.vaihe;
			} catch {
				/* sovellus sulkeutuu */
			}
		}, 700);
		try {
			await komento('paivitys_asenna', { versio: v });
			this.vaihe = (await komento<string>('paivitys_tila').catch(() => '')) || 'asennetaan';
		} catch (e) {
			this.vaihe = `virhe: ${String(e)}`;
		} finally {
			clearInterval(seuraa);
		}
	}
}

export const paivitys = new Paivitys();
