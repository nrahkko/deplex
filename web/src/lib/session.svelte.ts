import { kayta, OLETUS } from './ilme';
import { kaytaUlkoasu } from './ulkoasu.svelte';
import type { Appearance, Me } from './types';

type Status = 'loading' | 'anon' | 'ready' | 'offline';

/** Sovelluksen kirjautumistila. Palvelin on totuuden lähde: profiili on istunnon tila. */
class Session {
	me = $state<Me | null>(null);
	status = $state<Status>('loading');
	appName = $state('Deplex');
	version = $state('');
	/** beta.18: toiveet Seerriin käytössä. */
	wishes = $state(false);
	/** Deplex 0.3: ylläpidon kytkimet ja sovellusten latauslinkit (`/api/config` → features). */
	features = $state<{ cast: boolean; download: boolean; tvApp: string | null; mobileApp: string | null }>({ cast: true, download: true, tvApp: null, mobileApp: null });
	/** 1.8: kappaletoiveet Radiopajaan. */
	songWishes = $state(false);
	/** Deplex 0.15: Radiopaja käytössä (live-radio ja podcastit myös ilman nauhoitusta). */
	radio = $state(false);
	radioLive = $state(false);
	radioPodcasts = $state(false);
	/** 1.6: sarjan puuttuvat jaksot (Sonarr) käytössä. */
	missingEpisodes = $state(false);
	/** beta.44: pelivirta (RomM) käytössä. */
	games = $state(false);
	/** 1.10: Kuvat (Immich) käytössä palvelimella (kuka näkee: `me.kuvat`). */
	photos = $state(false);
	/** 0.28.0: matkaversiot (offline-lataus) käytössä palvelimella; null = asetusta ei vielä luettu. */
	matka = $state<boolean | null>(null);
	/** beta.26: osoitepalvelu (cast Media-televisioon myös mesh päällä); null = ei käytössä. */
	osoitepalvelu: string | null = null;
	/** J3: kirjautumistavat ja asennuksen tila (/api/auth/methods). */
	methods = $state<{ local: boolean; oidc: boolean; needsSetup: boolean; httpWarning: boolean } | null>(null);

	async loadMethods(): Promise<void> {
		try {
			const res = await fetch('/api/auth/methods', { headers: { Accept: 'application/json' } });
			if (res.ok) {
				const m = await res.json();
				this.methods = { local: !!m.local, oidc: !!m.oidc, needsSetup: !!m.needsSetup, httpWarning: !!m.httpWarning };
			}
		} catch {
			/* kirjautumissivu toimii ilman */
		}
	}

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
				this.radio = c.radio === true;
				this.radioLive = c.radioLive === true;
				this.radioPodcasts = c.radioPodcasts === true;
				this.missingEpisodes = c.missingEpisodes === true;
				this.games = c.games === true;
				if (c.features) this.features = { cast: c.features.cast !== false, download: c.features.download !== false, tvApp: c.features.tvApp ?? null, mobileApp: c.features.mobileApp ?? null };
				this.photos = c.photos === true;
				this.matka = c.matka === true;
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
		kaytaUlkoasu(me.profile?.appearance?.skin, me.skins);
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

export function login(next?: string, reauth = false, provider?: 'oidc'): void {
	const params = new URLSearchParams();
	params.set('next', next ?? location.pathname + location.search);
	if (reauth) params.set('reauth', '1');
	if (provider) params.set('provider', provider);
	// Ydin ohjaa OIDC-palvelimelle tai omalle /login-sivulle (paikalliset tilit).
	location.href = `/auth/login?${params}`;
}
