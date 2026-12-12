<script lang="ts">
	import { goto } from '$app/navigation';
	import { t } from '$lib/i18n';
	import { matka, type Kohde } from '$lib/matka.svelte';
	import Icon from '$lib/components/Icon.svelte';

	// 1.15.0: "Lataa matkalle" kohteen sivulla (elokuva, jakso) ja jaksolistassa (pieni = vain kuvake).
	let { kohde, pieni = false }: { kohde: Kohde; pieni?: boolean } = $props();

	const l = $derived(matka.kohteelle(kohde.id));
	let busy = $state(false);
	let virhe = $state(false);

	const p = (x: number) => Math.min(99, Math.round(x * 100));
	const teksti = $derived.by(() => {
		if (!l) return t.matka.lataa;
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

	async function paina(): Promise<void> {
		if (busy) return;
		virhe = false;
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
</script>

{#if pieni}
	<button
		class="ep-matka"
		class:valmis={l?.tila === 'valmis'}
		type="button"
		onclick={paina}
		disabled={busy}
		aria-label={`${teksti}: ${kohde.name}`}
		title={virhe ? t.matka.virhe : teksti}
		data-matka-jakso={l?.tila ?? 'ei'}
	>
		<Icon name={l?.tila === 'valmis' ? 'check' : 'download'} size="1.1em" />
		{#if l && l.tila !== 'valmis'}<span class="pros">{l.tila === 'ladataan' && l.koko ? p(l.ladattu / l.koko) : l.tila === 'palvelin' ? p(l.edistys) : ''}</span>{/if}
	</button>
{:else}
	<button class="btn quiet" type="button" onclick={paina} disabled={busy} title={t.matka.lataaOhje} data-matka-nappi={l?.tila ?? 'ei'}>
		<Icon name={l?.tila === 'valmis' ? 'check' : 'download'} />{teksti}
	</button>
	{#if virhe}<span class="virhe" role="alert">{t.matka.virhe}</span>{/if}
{/if}

<style>
	.ep-matka {
		display: inline-flex;
		align-items: center;
		gap: 0.15rem;
		background: none;
		border: 0;
		color: inherit;
		padding: 0.5rem;
		opacity: 0.85;
	}
	.ep-matka.valmis {
		color: var(--ok, #6fdc8c);
	}
	.pros {
		font-size: 0.75em;
	}
	.virhe {
		color: var(--danger, #ff8a8a);
		font-size: var(--fs-s);
	}
</style>
