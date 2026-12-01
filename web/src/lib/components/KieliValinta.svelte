<script lang="ts">
	// beta.29 (päätös 1.11.2026, vikailmoitus d11b2c92): kielivalikko profiilivalintaan ja Asetuksiin.
	// Kieli tallentuu tähän selaimeen (laitekohtainen, päätös 1.11.: "Laitteelle"). Vaihto lataa sivun uudelleen,
	// jotta kaikki tekstit ja päivämäärät vaihtuvat kerralla.
	import { asetaKieli, locale, t, valikonKielet, type Kieli } from '$lib/i18n';

	let { compact = false }: { compact?: boolean } = $props();
	const kielet = valikonKielet();

	function vaihda(e: Event): void {
		const k = (e.currentTarget as HTMLSelectElement).value as Kieli;
		if (k !== locale) asetaKieli(k);
	}
</script>

<label class="kieli" class:compact>
	<span class="globe" aria-hidden="true">
		<svg viewBox="0 0 24 24" width="1.1em" height="1.1em" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round">
			<circle cx="12" cy="12" r="9" />
			<path d="M3 12h18M12 3c2.6 2.8 3.9 5.8 3.9 9s-1.3 6.2-3.9 9M12 3C9.4 5.8 8.1 8.8 8.1 12s1.3 6.2 3.9 9" />
		</svg>
	</span>
	<span class="sr">{t.kieli.label}</span>
	<select value={locale} onchange={vaihda} data-testid="kielivalinta">
		{#each kielet as k (k.koodi)}
			<option value={k.koodi} lang={k.koodi}>{k.nimi}</option>
		{/each}
	</select>
</label>

<style>
	.kieli {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		color: var(--muted, inherit);
	}

	select {
		font: inherit;
		color: inherit;
		background: transparent;
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.35rem 0.8rem;
		cursor: pointer;
	}

	select:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 2px;
	}

	option {
		color: #111;
	}

	.compact select {
		padding: 0.25rem 0.6rem;
		font-size: 0.9rem;
	}

	.sr {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
		white-space: nowrap;
	}
</style>
