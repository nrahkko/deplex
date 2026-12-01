<script lang="ts">
	import { sized } from '$lib/api';
	import type { Item } from '$lib/types';

	// Esittäjä: pyöreä kuva, ilman kuvaa nimen alkukirjaimet.
	let { item, fill = false }: { item: Item; fill?: boolean } = $props();

	const src = $derived(sized(item.images.poster, 240));
	const initials = $derived(
		item.name
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0]?.toLocaleUpperCase('fi'))
			.join('')
	);
	let failed = $state(false);
	let loaded = $state(false);
</script>

<a class="artist" class:fill href={`/esittaja/${item.id}`} data-sveltekit-preload-data="tap">
	<span class="art">
		{#if src && !failed}
			<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} onerror={() => (failed = true)} />
		{:else}
			<span class="initials title-font" aria-hidden="true">{initials}</span>
		{/if}
	</span>
	<span class="name">{item.name}</span>
</a>

<style>
	.artist {
		display: grid;
		justify-items: center;
		align-content: start;
		gap: 0.6rem;
		width: clamp(6.6rem, 5rem + 5vw, 10.5rem);
		flex: none;
		text-align: center;
		border-radius: var(--radius);
	}

	.artist.fill {
		width: auto;
	}

	.art {
		position: relative;
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 1;
		border-radius: 50%;
		overflow: hidden;
		background: linear-gradient(160deg, var(--night-3), var(--night-1));
		box-shadow: var(--shadow);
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

	.initials {
		font-size: var(--fs-2xl);
		color: var(--frost);
	}

	.artist:hover .art,
	.artist:focus-visible .art {
		transform: translateY(-3px);
	}

	.artist:focus-visible {
		outline: none;
	}

	.artist:focus-visible .art {
		outline: var(--focus);
		outline-offset: 3px;
	}

	.name {
		font-size: var(--fs-s);
		font-weight: 600;
		line-height: 1.3;
		max-width: 100%;
		overflow-wrap: anywhere;
	}
</style>
