// Vikailmoituksen avaaminen mistä tahansa näkymästä (beta.12). Itse lomake on
// `BugReport.svelte`, joka on asettelussa kerran.

export type ReportSource = 'valikko' | 'elokuva' | 'suora';

/**
 * Valmiit valinnat avauspaikan mukaan (beta.13). Koodit samat kuin ytimessä (`CATEGORIES`)
 * ja TV-sovelluksessa. Jokainen vastaa vianetsinnän haaraa: esimerkiksi `patkii` = verkko,
 * palvelimen muunnos vai laite; ks. soittimen `snapshot` ja palvelimen `palvelin`.
 */
export const CATEGORY_SETS: Record<ReportSource, readonly string[]> = {
	elokuva: ['ei_ala', 'patkii', 'nykii', 'epatarkka', 'varit', 'aani', 'tahdistus', 'tekstitys', 'kelaus', 'muu'],
	suora: ['ei_ala', 'patkii', 'kanava', 'nykii', 'epatarkka', 'aani', 'tahdistus', 'tekstitys', 'muu'],
	valikko: ['kaatuu', 'hidas', 'puuttuu', 'kirjautuminen', 'muu']
};

class BugReport {
	isOpen = $state(false);
	source = $state<ReportSource>('valikko');
	itemId = $state<string | null>(null);
	/** Avaajan tilannekuva (esim. soittimen tila) avaushetkellä. */
	snapshot = $state.raw<Record<string, unknown> | null>(null);

	open(source: ReportSource, opts: { itemId?: string | null; snapshot?: Record<string, unknown> } = {}): void {
		this.source = source;
		this.itemId = opts.itemId ?? null;
		this.snapshot = opts.snapshot ?? null;
		this.isOpen = true;
	}

	close(): void {
		this.isOpen = false;
		this.snapshot = null;
		this.itemId = null;
	}
}

export const bugReport = new BugReport();
