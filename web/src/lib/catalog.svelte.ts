import { get } from './api';
import type { Library, ModuleStatus } from './types';

/** Profiilikohtaiset kirjastot ja moduulit, haetaan kerran profiilin vaihtuessa. */
class Catalog {
	libraries = $state<Library[]>([]);
	modules = $state<ModuleStatus[]>([]);
	loadedFor = $state<string | null>(null);
	/** Kirjastot haettu tälle profiilille. */
	ready = $state(false);

	async load(profileId: string): Promise<void> {
		if (this.loadedFor === profileId) return;
		this.loadedFor = profileId;
		this.ready = false;
		try {
			const [libs, mods] = await Promise.all([
				get<{ libraries: Library[] }>('/api/libraries'),
				get<{ modules: ModuleStatus[] }>('/api/modules')
			]);
			this.libraries = libs.libraries;
			this.modules = mods.modules.filter((m) => m.available);
			this.ready = true;
			this.virheita = 0;
		} catch {
			// B15 (beta.43.6): ei heti uudelleen. `loadedFor` nollautui heti, ja +layoutin efekti (joka lukee sen)
			// haki uudelleen saman tien → satoja pyyntöjä sekunnissa pysyvän virheen aikana. Nyt viive 1, 2, 4 … 30 s.
			this.virheita += 1;
			const viive = Math.min(30_000, 1000 * 2 ** (this.virheita - 1));
			setTimeout(() => {
				if (this.loadedFor === profileId && !this.ready) this.loadedFor = null;
			}, viive);
		}
	}

	private virheita = 0;

	/** 0.36.0: linkkikorttien muutoksen jälkeen (ylläpito) palvelut heti uudelleen. */
	async reloadModules(): Promise<void> {
		try {
			this.modules = (await get<{ modules: ModuleStatus[] }>('/api/modules')).modules.filter((m) => m.available);
		} catch {
			/* seuraava lataus korjaa */
		}
	}

	reset(): void {
		this.virheita = 0;
		this.ready = false;
		this.libraries = [];
		this.modules = [];
		this.loadedFor = null;
	}

	library(id: string): Library | undefined {
		return this.libraries.find((l) => l.id === id);
	}
}

export const catalog = new Catalog();
