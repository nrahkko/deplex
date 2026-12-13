<script lang="ts">
	import { goto } from '$app/navigation';
	import { t } from '$lib/i18n';
	import { matka, type Kohde } from '$lib/matka.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Pudotus from '$lib/components/Pudotus.svelte';

	// 1.18 / Deplex 0.33.0 (M1, M3; päätös 13.12.2026): yksi Lataa-painike. Kun tapoja on kaksi (matkaversio ja
	// alkuperäinen tiedosto), painike avaa valinnan ja kertoo eron. Kun tapoja on yksi (puhelinsovellus, jossa lataus
	// menee sovelluksen latauksiin, tai matkaversiot pois), painike tekee sen suoraan.
	let {
		kohde,
		pieni = false,
		tiedosto = null,
		varattu = false
	}: {
		kohde: Kohde;
		pieni?: boolean;
		/** Alkuperäisen tiedoston lataus (selaimen latauksiin tai puhelinsovelluksen latauksiin); null = ei sallittu. */
		tiedosto?: (() => void) | null;
		varattu?: boolean;
	} = $props();

	const l = $derived(matka.kohteelle(kohde.id));
	const matkalle = $derived(matka.sallittu);
	let busy = $state(false);
	let virhe = $state(false);
	let auki = $state(false);

	const p = (x: number) => Math.min(99, Math.round(x * 100));
	const tila = $derived.by(() => {
		if (!l) return null;
		switch (l.tila) {
			case 'palvelin':
				return t.matka.valmistellaan(p(l.edistys));
			case 'jonossa':
				return t.matka.jonossa;
			case 'ladataan':
				return t.matka.ladataan(l.koko ? p(l.ladattu / l.koko) : 0);
			case 'pysaytetty':
				return t.matka.pysaytetty;
			case 'valmis':
				return t.matka.ladattu;
			default:
				return t.matka.uudelleen;
		}
	});
	const pros = $derived(l && l.tila === 'ladataan' && l.koko ? p(l.ladattu / l.koko) : l && l.tila === 'palvelin' ? p(l.edistys) : null);
	const tiedostoNimi = $derived(t.item.download);

	async function ilmanVerkkoa(): Promise<void> {
		if (busy) return;
		virhe = false;
		auki = false;
		if (l?.tila === 'valmis' || l?.tila === 'ladataan' || l?.tila === 'palvelin' || l?.tila === 'jonossa') {
			goto('/lataukset');
			return;
		}
		if (l && (l.tila === 'pysaytetty' || l.tila === 'virhe' || l.tila === 'puuttuu')) {
			matka.jatka(l.avain);
			return;
		}
		busy = true;
		try {
			await matka.lisaa(kohde);
		} catch {
			virhe = true;
		} finally {
			busy = false;
		}
	}

	function alkuperainen(): void {
		auki = false;
		tiedosto?.();
	}
</script>

{#snippet sisalto()}
	<Icon name={l?.tila === 'valmis' ? 'check' : 'download'} size={pieni ? '1.1em' : undefined} />
	{#if pieni}
		{#if pros != null}<span class="pros">{pros}</span>{/if}
	{:else}
		<!-- data-lataus-tila: latauksen tila kielestä riippumatta (testit). -->
		<span data-lataus-tila={l?.tila ?? 'ei'}>{tila ?? t.lataa.otsikko}</span>
	{/if}
{/snippet}

{#if matkalle && tiedosto}
	<Pudotus
		bind:auki
		luokka={pieni ? 'ep-pyorea' : 'btn quiet tiivis'}
		nimi={pieni ? `${t.lataa.otsikko}: ${kohde.name}` : undefined}
		otsikko={virhe ? t.matka.virhe : (tila ?? t.lataa.otsikko)}
		oikea={pieni}
		disabled={busy}
		tunniste={pieni ? 'lataa-jakso' : 'lataa'}
		nappi={sisalto}
	>
		<button class="tapa" type="button" onclick={ilmanVerkkoa} disabled={busy} data-matka-nappi={l?.tila ?? 'ei'}>
			<Icon name={l?.tila === 'valmis' ? 'check' : 'matka'} />
			<span><strong>{tila ?? t.lataa.ilmanVerkkoa}</strong><small>{t.lataa.ilmanVerkkoaOhje}</small></span>
		</button>
		<button class="tapa" type="button" onclick={alkuperainen} disabled={varattu} data-lataa={pieni ? 'jakso' : ''}>
			<Icon name="download" />
			<span><strong>{t.lataa.tiedosto}</strong><small>{t.lataa.tiedostoOhje}</small></span>
		</button>
	</Pudotus>
{:else if matkalle}
	<button
		class={pieni ? 'ep-pyorea' : 'btn quiet tiivis'}
		type="button"
		onclick={ilmanVerkkoa}
		disabled={busy}
		aria-label={pieni ? `${tila ?? t.matka.lataa}: ${kohde.name}` : undefined}
		title={virhe ? t.matka.virhe : (tila ?? t.matka.lataaOhje)}
		data-matka-nappi={l?.tila ?? 'ei'}
	>
		{@render sisalto()}
	</button>
{:else if tiedosto}
	<button
		class={pieni ? 'ep-pyorea' : 'btn quiet tiivis'}
		type="button"
		onclick={alkuperainen}
		disabled={varattu}
		aria-label={pieni ? `${tiedostoNimi}: ${kohde.name}` : undefined}
		title={tiedostoNimi}
		data-lataa={pieni ? 'jakso' : ''}
	>
		<Icon name="download" size={pieni ? '1.1em' : undefined} />{#if !pieni}{t.lataa.otsikko}{/if}
	</button>
{/if}
{#if virhe && !pieni}<span class="virhe" role="alert">{t.matka.virhe}</span>{/if}

<style>
	:global(.ep-pyorea) {
		display: inline-grid;
		grid-auto-flow: column;
		place-items: center;
		gap: 0.25rem;
		min-width: 2.5rem;
		min-height: 2.5rem;
		padding: 0 0.5rem;
		border: 0;
		border-radius: 999px;
		background: rgb(0 0 0 / 0.45);
		color: var(--snow);
		cursor: pointer;
	}

	:global(.ep-pyorea:hover),
	:global(.ep-pyorea:focus-visible) {
		background: var(--sun);
		color: var(--sun-ink);
	}

	:global(.ep-pyorea[aria-pressed='true']) {
		color: var(--sun);
	}

	.pros {
		font-size: 0.75rem;
		font-variant-numeric: tabular-nums;
	}

	.tapa {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 0.7rem;
		align-items: center;
		padding: 0.6rem 0.7rem;
		border: 0;
		border-radius: 8px;
		background: transparent;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}

	.tapa:hover,
	.tapa:focus-visible {
		background: var(--night-1);
	}

	.tapa span {
		display: grid;
		gap: 0.1rem;
	}

	.tapa small {
		color: var(--mist);
		font-size: 0.82rem;
	}

	.virhe {
		align-self: center;
		font-size: 0.9rem;
		color: var(--danger, #ff8a7a);
	}
</style>
