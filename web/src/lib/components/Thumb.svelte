<script lang="ts">
	import { sized } from '$lib/api';
	import { episodeCode, remaining } from '$lib/format';
	import { t } from '$lib/i18n';
	import type { Item } from '$lib/types';
	import Icon from './Icon.svelte';

	// Leveä kortti: jatka katselua ja seuraavat jaksot. beta.50 (päätös 8.11.2026): kuvan klikkaus avaa soittimen suoraan,
	// nimen klikkaus avaa tietonäkymän (esim. lataamista varten). `play=false` (haku): koko kortti avaa tietonäkymän.
	let { item, play = true }: { item: Item; play?: boolean } = $props();

	const img = $derived(item.images.still ?? item.images.thumb ?? item.images.backdrop);
	const src = $derived(sized(img, 480));
	const progress = $derived(item.userData?.progress ?? 0);
	const title = $derived(item.type === 'episode' ? (item.seriesName ?? item.name) : item.name);
	const code = $derived(item.type === 'episode' ? episodeCode(item.seasonNumber, item.indexNumber) : null);
	const sub = $derived(item.type === 'episode' ? item.name : item.year ? String(item.year) : '');
	const left = $derived(progress > 0 ? remaining(item.runtimeTicks, item.userData?.positionTicks ?? 0) : null);
	const playHref = $derived(play ? `/katso/${item.id}` : `/kohde/${item.id}`);
	const detailHref = $derived(`/kohde/${item.id}`);
	let loaded = $state(false);
</script>

<div class="thumb">
	<a class="art" href={playHref} aria-label={play ? `${t.item.watch}: ${title}` : undefined} tabindex={play ? undefined : -1} aria-hidden={play ? undefined : true} data-kortti-kuva>
		{#if src}
			<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} />
		{/if}
		<span class="play"><Icon name="play" size="1.3em" /></span>
		{#if progress > 0.01}
			<span class="progress" style:--p={progress}></span>
		{/if}
	</a>
	<a class="text-link" href={detailHref} data-kortti-nimi>
		<span class="name">{title}</span>
		<span class="sub">
			{#if code}<span class="code">{code}</span>{/if}
			{#if sub}<span class="text">{sub}</span>{/if}
			{#if left}<span class="left">{left}</span>{/if}
		</span>
	</a>
</div>

<style>
	.thumb {
		display: grid;
		gap: 0.1rem;
		width: var(--thumb-w);
		flex: none;
		border-radius: var(--radius);
	}

	.art {
		display: block;
		position: relative;
		aspect-ratio: 16 / 9;
		border-radius: var(--radius);
		overflow: hidden;
		background: var(--night-2);
		box-shadow: var(--shadow);
		margin-bottom: 0.45rem;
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

	.play {
		position: absolute;
		left: 0.7rem;
		bottom: 0.9rem;
		display: grid;
		place-items: center;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 50%;
		background: var(--scrim);
		color: var(--snow);
		opacity: 0.92;
		transition: background 0.15s var(--ease), color 0.15s var(--ease);
	}

	.art:hover .play,
	.art:focus-visible .play {
		background: var(--sun);
		color: var(--sun-ink);
	}

	.art {
		outline: none;
	}

	.art:focus-visible {
		outline: var(--focus);
		outline-offset: 3px;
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

	.text-link {
		display: grid;
		gap: 0.1rem;
		border-radius: 4px;
	}

	.text-link:hover .name {
		color: var(--sun);
	}

	.text-link:focus-visible {
		outline: var(--focus);
		outline-offset: 2px;
	}

	.name {
		font-weight: 600;
		font-size: var(--fs-s);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.sub {
		display: flex;
		gap: 0.6rem;
		font-size: var(--fs-xs);
		color: var(--frost);
		white-space: nowrap;
		overflow: hidden;
	}

	.sub .text {
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.code {
		flex: none;
		font-variant-numeric: tabular-nums;
	}

	.left {
		flex: none;
		color: var(--sun);
	}
</style>
