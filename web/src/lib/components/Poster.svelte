<script lang="ts">
	import { sized } from '$lib/api';
	import { blurhashUrl } from '$lib/blurhash';
	import { t } from '$lib/i18n';
	import type { Item } from '$lib/types';
	import Icon from './Icon.svelte';
	import { ulkoasu } from '$lib/ulkoasu.svelte';

	// fill: täyttää ruudukon solun (kirjasto, haku); muuten rivin vakioleveys.
	let { item, width = 220, fill = false }: { item: Item; width?: number; fill?: boolean } = $props();

	// 0.37.0: ulkoasun vaakakortit riveillä (kirjastojen ja haun ruudukot pysyvät julisteina).
	const vaaka = $derived(!fill && ulkoasu.asettelu.kortit === 'vaaka');
	const vaakakuva = $derived(item.images.thumb ?? item.images.backdrop ?? item.images.still);
	const src = $derived(vaaka && vaakakuva ? sized(vaakakuva, Math.round(width * 1.8)) : sized(item.images.poster, width));
	const placeholder = $derived(blurhashUrl(vaaka && vaakakuva ? (item.images.backdropHash ?? item.images.posterHash) : item.images.posterHash));
	const progress = $derived(item.userData?.progress ?? 0);
	const unplayed = $derived(item.type === 'series' ? item.userData?.unplayed : null);
	let loaded = $state(false);
	let failed = $state(false);
</script>

<a class="poster" class:fill class:vaaka href={`/kohde/${item.id}`} data-sveltekit-preload-data="tap" data-osa="kortti">
	<div class="art" style:background-image={placeholder ? `url(${placeholder})` : undefined}>
		{#if src && !failed}
			<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} onerror={() => (failed = true)} />
		{/if}
		{#if !src || failed}
			<span class="fallback title-font">{item.name}</span>
		{/if}
		{#if item.userData?.played}
			<span class="badge played" role="img" aria-label={t.item.played}><Icon name="check" size="0.95em" /></span>
		{:else if unplayed}
			<span class="badge count">{unplayed}</span>
		{/if}
		{#if progress > 0.01 && !item.userData?.played}
			<span class="progress" style:--p={progress}></span>
		{/if}
	</div>
	<span class="name">{item.name}</span>
	{#if item.uutuus}
		<!-- 1.3: Uutta sinulle -rivi. -->
		<span class="uutuus" data-uutuus={item.uutuus.laji}>{t.uutuudet.kortti(item.uutuus.laji, item.uutuus.maara ?? 0)}</span>
	{:else if item.year}<span class="year">{item.year}</span>{/if}
</a>

<style>
	.poster {
		display: grid;
		align-content: start;
		gap: 0.15rem;
		width: var(--poster-w);
		flex: none;
		border-radius: var(--radius);
	}

	.poster.fill {
		width: auto;
	}

	.poster.vaaka {
		width: var(--thumb-w);
	}

	.poster.vaaka .art {
		aspect-ratio: 16 / 9;
	}

	.art {
		position: relative;
		aspect-ratio: 2 / 3;
		border-radius: var(--radius);
		overflow: hidden;
		background-color: var(--night-2);
		background-size: cover;
		box-shadow: var(--shadow);
		margin-bottom: 0.45rem;
		transition:
			transform 0.18s var(--ease),
			box-shadow 0.18s var(--ease);
	}

	img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0;
		transition: opacity 0.25s var(--ease);
	}

	img.loaded {
		opacity: 1;
	}

	.fallback {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		padding: 0.8rem;
		text-align: center;
		font-size: var(--fs-l);
		color: var(--frost);
		background: linear-gradient(160deg, var(--night-2), var(--night-1));
	}

	.poster:hover .art,
	.poster:focus-visible .art {
		transform: translateY(-3px);
	}

	.poster:focus-visible {
		outline: none;
	}

	.poster:focus-visible .art {
		outline: var(--focus);
		outline-offset: 3px;
	}

	.badge {
		position: absolute;
		top: 0.45rem;
		right: 0.45rem;
		display: grid;
		place-items: center;
		min-width: 1.6rem;
		height: 1.6rem;
		padding: 0 0.4rem;
		border-radius: 999px;
		font-size: var(--fs-xs);
		font-weight: 700;
	}

	.played {
		background: var(--lichen);
		color: #0b1a13;
	}

	.count {
		background: var(--sun);
		color: var(--sun-ink);
	}

	.progress {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 4px;
		background: rgb(0 0 0 / 0.55);
	}

	.progress::after {
		content: '';
		position: absolute;
		inset: 0;
		width: calc(var(--p) * 100%);
		background: var(--sun);
	}

	.name {
		font-size: var(--fs-s);
		font-weight: 600;
		line-height: 1.3;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.year {
		font-size: var(--fs-xs);
		color: var(--frost);
	}

	.uutuus {
		font-size: var(--fs-xs);
		font-weight: 650;
		color: var(--sun);
	}
</style>
