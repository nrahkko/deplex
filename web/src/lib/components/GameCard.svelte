<script lang="ts">
	import { sized } from '$lib/api';
	import { t } from '$lib/i18n';
	import type { GameItem } from '$lib/types';

	// beta.44 (päätös 7.11.2026, pelivirta): pelikortti etusivun pelirivillä. Kansikuva tulee ytimen kautta
	// (`/pelikuva/{id}`); kortti avaa pelin RomM:ssä uuteen välilehteen (RomM vaatii oman kirjautumisensa).
	let { game, width = 180 }: { game: GameItem; width?: number } = $props();

	const src = $derived(game.image ? sized(game.image, width) : undefined);
	let loaded = $state(false);
	let failed = $state(false);
</script>

<a class="game" href={game.url} target="_blank" rel="noopener noreferrer" title={`${game.name} · ${game.platform}`} data-peli={game.id}>
	<div class="art">
		{#if src && !failed}
			<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} onerror={() => (failed = true)} />
		{:else}
			<span class="fallback title-font">{game.name}</span>
		{/if}
		<span class="open" aria-hidden="true">{t.etusivu.gameOpen}</span>
	</div>
	<span class="name">{game.name}</span>
	{#if game.platform}<span class="line">{game.platform}</span>{/if}
</a>

<style>
	.game {
		width: var(--poster-w);
		flex: none;
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
		color: inherit;
		text-decoration: none;
		border-radius: var(--radius, 12px);
		outline-offset: 3px;
	}

	.art {
		position: relative;
		aspect-ratio: 3 / 4;
		border-radius: var(--radius, 12px);
		overflow: hidden;
		background: var(--night-2, #1b2230);
		display: grid;
		place-items: center;
	}

	img {
		width: 100%;
		height: 100%;
		object-fit: contain;
		opacity: 0;
		transition: opacity 0.25s ease;
	}

	img.loaded {
		opacity: 1;
	}

	.fallback {
		padding: 0.8rem;
		text-align: center;
		font-size: var(--fs-s);
		color: var(--mist);
	}

	.open {
		position: absolute;
		inset: auto 0.5rem 0.5rem auto;
		padding: 0.2rem 0.6rem;
		border-radius: 999px;
		background: rgb(10 14 20 / 0.82);
		color: #fff;
		font-size: var(--fs-xs);
		opacity: 0;
		transition: opacity 0.15s ease;
	}

	.game:hover .open,
	.game:focus-visible .open {
		opacity: 1;
	}

	.game:hover .art,
	.game:focus-visible .art {
		box-shadow: 0 0 0 2px var(--sun);
	}

	.name {
		font-size: var(--fs-s);
		line-height: 1.25;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.line {
		font-size: var(--fs-xs);
		color: var(--mist);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
