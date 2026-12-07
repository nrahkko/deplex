import { kayta, OLETUS } from './ilme';
import type { Appearance, Me } from './types';

type Status = 'loading' | 'anon' | 'ready' | 'offline';

/** Sovelluksen kirjautumistila. Palvelin on totuuden lähde: profiili on istunnon tila. */
class Session {
	me = $state<Me | null>(null);
	status = $state<Status>('loading');
	appName = $state('Media');
	version = $state('');
	/** beta.18: toiveet Seerriin käytössä. */
	wishes = $state(false);
	/** 1.8: kappaletoiveet Radiopajaan. */
	songWishes = $state(false);
	/** 1.6: sarjan puuttuvat jaksot (Sonarr) käytössä. */
	missingEpisodes = $state(false);
	/** beta.44: pelivirta (RomM) käytössä. */
	games = $state(false);
	/** 1.10: Kuvat (Immich) käytössä palvelimella (kuka näkee: `me.kuvat`). */
	photos = $state(false);
	/** beta.26: osoitepalvelu (cast Media-televisioon myös mesh päällä); null = ei käytössä. */
	osoitepalvelu: string | null = null;

	async refresh(): Promise<void> {
		try {
			const res = await fetch('/api/me', { credentials: 'same-origin', headers: { Accept: 'application/json' } });
			if (res.status === 401) {
				// beta.43.1: runko luetaan loppuun, jotta selain vapauttaa pyynnön (no-store-vastausta ei lueta
				// välimuistiin, ja lukematon runko jäisi roikkumaan: Playwrightin networkidle ei täyttynyt).
				await res.body?.cancel().catch(() => {});
				this.me = null;
				this.status = 'anon';
				return;
			}
			if (!res.ok) {
				await res.body?.cancel().catch(() => {});
				throw new Error(String(res.status));
			}
			this.set(await res.json());
		} catch {
			this.status = this.me ? 'ready' : 'offline';
		}
	}

	async loadConfig(): Promise<void> {
		try {
			const res = await fetch('/api/config', { headers: { Accept: 'application/json' } });
			if (res.ok) {
				const c = await res.json();
				this.appName = c.appName;
				this.version = c.version;
				this.wishes = c.wishes === true;
				this.songWishes = c.songWishes === true;
				this.missingEpisodes = c.missingEpisodes === true;
				this.games = c.games === true;
				this.photos = c.photos === true;
				this.osoitepalvelu = typeof c.osoitepalvelu === 'string' ? c.osoitepalvelu : null;
				document.title = c.appName;
			}
		} catch {
			/* oletusnimi riittää */
		}
	}

	set(me: Me): void {
		this.me = me;
		this.status = 'ready';
		applyTheme(me.profile?.theme ?? 'yo', me.profile?.appearance);
	}

	loggedOut(): void {
		this.me = null;
		this.status = 'anon';
	}

	profileLost(): void {
		if (this.me) this.me = { ...this.me, profile: null };
	}
}

/** Teema ja ulkoasu juurielementille (beta.45: oma teema, tekstin koko ja tiheys, ks. `ilme.ts`). */
export function applyTheme(theme: string, appearance?: Appearance): void {
	kayta(theme, appearance ?? OLETUS);
}

export const session = new Session();

export function login(next?: string, reauth = false): void {
	const params = new URLSearchParams();
	params.set('next', next ?? location.pathname + location.search);
	if (reauth) params.set('reauth', '1');
	location.href = `/auth/login?${params}`;
}
