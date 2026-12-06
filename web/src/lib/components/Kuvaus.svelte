<script lang="ts">
	import { untrack } from 'svelte';
	import { t } from '$lib/i18n';

	// 1.9.1 (päätös 6.12.2026): pitkä kuvaus rajataan kolmeen riviin, ja "Lue lisää" avaa koko tekstin.
	// Painike näkyy vain, jos teksti oikeasti ylittää rajan (mitataan, ei merkkimäärää).
	let { text, lines = 3 }: { text: string; lines?: number } = $props();

	let el = $state<HTMLParagraphElement>();
	let open = $state(false);
	let overflow = $state(false);

	function measure(): void {
		if (!el || open) return;
		overflow = el.scrollHeight > el.clientHeight + 2;
	}

	// Uusi teksti (toinen kohde) sulkee kuvauksen ja mittaa uudelleen; avaaminen ei käynnistä tätä uudelleen.
	$effect(() => {
		void text;
		const p = el;
		if (!p) return;
		untrack(() => {
			open = false;
			measure();
		});
		const ro = new ResizeObserver(() => untrack(measure));
		ro.observe(p);
		return () => ro.disconnect();
	});
</script>

<div class="kuvaus">
	<p bind:this={el} class="overview" class:open style:--rivit={lines} data-kuvaus={open ? 'auki' : 'kiinni'}>{text}</p>
	{#if overflow || open}
		<button type="button" class="lue" aria-expanded={open} onclick={() => (open = !open)} data-kuvaus-lue>
			{open ? t.item.readLess : t.item.readMore}
		</button>
	{/if}
</div>

<style>
	.kuvaus {
		display: grid;
		gap: 0.3rem;
		justify-items: start;
		max-width: 38rem;
	}

	.overview {
		margin: 0;
		color: color-mix(in oklab, var(--snow) 86%, var(--frost));
		line-height: 1.6;
		display: -webkit-box;
		-webkit-line-clamp: var(--rivit);
		line-clamp: var(--rivit);
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.overview.open {
		display: block;
	}

	.lue {
		padding: 0.2rem 0;
		border: 0;
		background: none;
		color: var(--sun);
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}

	.lue:hover {
		text-decoration: underline;
	}

	.lue:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 3px;
		border-radius: 4px;
	}
</style>
