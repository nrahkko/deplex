<script lang="ts">
	import { sized } from '$lib/api';
	import { blurhashUrl } from '$lib/blurhash';
	import { t } from '$lib/i18n';
	import { music } from '$lib/music.svelte';
	import type { Item } from '$lib/types';
	import Icon from './Icon.svelte';

	// Neliön muotoinen albumikortti. fill: täyttää ruudukon solun; muuten rivin vakioleveys.
	let { item, width = 220, fill = false, showArtist = true }: { item: Item; width?: number; fill?: boolean; showArtist?: boolean } = $props();

	const src = $derived(sized(item.images.poster, width));
	const placeholder = $derived(blurhashUrl(item.images.posterHash));
	const mine = $derived(music.current?.albumId === item.id);
	const sounding = $derived(mine && music.playing);
	const line = $derived(showArtist ? (item.albumArtist ?? '') : item.year ? String(item.year) : '');
	let loaded = $state(false);
	let failed = $state(false);

	function quick(e: MouseEvent): void {
		e.preventDefault();
		e.stopPropagation();
		if (mine) music.toggle();
		else music.playAlbum(item.id).catch(() => {});
	}
</script>

<div class="album" class:fill class:mine>
	<a href={`/albumi/${item.id}`} data-sveltekit-preload-data="tap">
		<div class="art" style:background-image={placeholder ? `url(${placeholder})` : undefined}>
			{#if src && !failed}
				<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} onerror={() => (failed = true)} />
			{:else}
				<span class="fallback title-font">{item.name}</span>
			{/if}
		</div>
		<span class="name">{item.name}</span>
		{#if line}<span class="line">{line}</span>{/if}
	</a>
	<button
		class="quick"
		class:sounding
		type="button"
		tabindex="-1"
		aria-label={sounding ? t.music.pause : t.music.playAlbum(item.name)}
		onclick={quick}
	>
		<Icon name={sounding ? 'pause' : 'play'} size="1.15em" />
	</button>
</div>

<style>
	.album {
		position: relative;
		width: var(--poster-w);
		flex: none;
		container-type: inline-size;
	}

	.album.fill {
		width: auto;
	}

	a {
		display: grid;
		align-content: start;
		gap: 0.15rem;
		border-radius: var(--radius);
	}

	.art {
		position: relative;
		aspect-ratio: 1;
		border-radius: var(--radius);
		overflow: hidden;
		background-color: var(--night-2);
		background-size: cover;
		box-shadow: var(--shadow);
		margin-bottom: 0.45rem;
		transition: transform 0.18s var(--ease);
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
		background:
			radial-gradient(circle at 50% 50%, transparent 0 18%, color-mix(in oklab, var(--night-3) 55%, transparent) 18.5% 19%, transparent 19.5%),
			linear-gradient(160deg, var(--night-2), var(--night-1));
	}

	a:hover .art,
	a:focus-visible .art {
		transform: translateY(-3px);
	}

	a:focus-visible {
		outline: none;
	}

	a:focus-visible .art {
		outline: var(--focus);
		outline-offset: 3px;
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

	.mine .name {
		color: var(--sun);
	}

	.line {
		font-size: var(--fs-xs);
		color: var(--frost);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.quick {
		position: absolute;
		/* Kannen oikea alakulma: kortin leveys on kannen sivu (vanhemmissa selaimissa likiarvo). */
		top: calc(100% - 6.4rem);
		top: calc(100cqi - 3.1rem);
		right: 0.55rem;
		display: none;
		place-items: center;
		width: 2.6rem;
		height: 2.6rem;
		border: 0;
		border-radius: 50%;
		background: var(--sun);
		color: var(--sun-ink);
		box-shadow: 0 6px 18px -6px rgb(0 0 0 / 0.6);
		cursor: pointer;
	}

	.quick.sounding {
		display: grid;
	}

	@media (hover: hover) {
		.album:hover .quick {
			display: grid;
		}
	}
</style>
