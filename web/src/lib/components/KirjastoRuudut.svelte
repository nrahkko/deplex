<script lang="ts">
	// 0.37.0: kirjastot isoina ruutuina nostokuvan alla (ulkoasun asettelu `kirjastoruudut`, esim. Keskiyö).
	import { sized } from '$lib/api';
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	const IKONIT: Record<string, string> = { movies: 'film', tvshows: 'series', music: 'musiikki', homevideos: 'kuvat' };
	const kirjastot = $derived(catalog.libraries.filter((l) => !l.radio).slice(0, 8));
</script>

{#if kirjastot.length > 1}
	<nav class="ruudut" aria-label={t.home.libraryTiles} data-osa="kirjastoruudut">
		{#each kirjastot as l, i (l.id)}
			<a href={`/kirjasto/${l.id}`} class="ruutu" style:--i={i} data-kirjastoruutu={l.id}>
				{#if l.image}<img src={sized(l.image, 480)} alt="" loading="lazy" decoding="async" />{/if}
				<span class="nimi"><Icon name={IKONIT[l.type] ?? 'grid'} size="1.2em" />{l.name}</span>
			</a>
		{/each}
	</nav>
{/if}

<style>
	.ruudut {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(14rem, 42vw), 1fr));
		gap: clamp(0.8rem, 1.6vw, 1.6rem);
		padding: 1.6rem var(--gutter) 0.4rem;
	}

	.ruutu {
		position: relative;
		display: grid;
		place-items: center;
		aspect-ratio: 16 / 9;
		overflow: hidden;
		border-radius: calc(var(--radius) + 2px);
		border: 3px solid rgb(249 249 249 / 0.1);
		background:
			radial-gradient(120% 90% at 30% 0%, color-mix(in oklab, var(--sun) calc(18% + var(--i) * 4%), transparent), transparent 70%),
			linear-gradient(160deg, var(--night-3), var(--night-1));
		box-shadow:
			rgb(0 0 0 / 0.69) 0 26px 30px -10px,
			rgb(0 0 0 / 0.73) 0 16px 10px -10px;
		color: var(--snow);
		transition:
			transform 0.25s var(--ease),
			border-color 0.25s var(--ease);
	}

	.ruutu img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0.45;
		transition: opacity 0.25s var(--ease);
	}

	.nimi {
		position: relative;
		display: inline-flex;
		align-items: center;
		gap: 0.45em;
		padding: 0 0.6rem;
		font-weight: 700;
		font-size: var(--fs-l);
		text-align: center;
		text-shadow: 0 2px 12px rgb(0 0 0 / 0.7);
	}

	.ruutu:hover,
	.ruutu:focus-visible {
		transform: scale(1.05);
		border-color: rgb(249 249 249 / 0.8);
		outline: none;
	}

	.ruutu:hover img,
	.ruutu:focus-visible img {
		opacity: 0.7;
	}

	@media (prefers-reduced-motion: reduce) {
		.ruutu {
			transition: none;
		}
		.ruutu:hover,
		.ruutu:focus-visible {
			transform: none;
		}
	}
</style>
