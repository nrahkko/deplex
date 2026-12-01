<script lang="ts">
	import { sized } from '$lib/api';
	import { clock, TICKS } from '$lib/format';
	import { t } from '$lib/i18n';
	import { artistLine, music } from '$lib/music.svelte';
	import type { Item } from '$lib/types';

	/**
	 * Kappalelista. Rivi on painike, joka aloittaa toiston siitä kappaleesta.
	 * currentIndex: jonossa sama kappale voi olla kahdesti, joten soiva rivi
	 * tunnistetaan paikasta eikä tunnisteesta.
	 */
	let {
		tracks,
		onplay,
		currentIndex,
		albumArtist = null,
		showCover = false,
		showAlbum = false,
		discs = 1
	}: {
		tracks: Item[];
		onplay: (index: number) => void;
		currentIndex?: number;
		albumArtist?: string | null;
		showCover?: boolean;
		showAlbum?: boolean;
		discs?: number;
	} = $props();

	const groups = $derived.by(() => {
		const indexed = tracks.map((track, i) => ({ track, i }));
		if (discs <= 1) return [{ disc: 0, rows: indexed }];
		const by = new Map<number, typeof indexed>();
		for (const r of indexed) {
			const d = r.track.seasonNumber ?? 1;
			by.set(d, [...(by.get(d) ?? []), r]);
		}
		return [...by.entries()].sort((a, b) => a[0] - b[0]).map(([disc, rows]) => ({ disc, rows }));
	});

	function isCurrent(track: Item, i: number): boolean {
		if (currentIndex !== undefined) return i === currentIndex && music.active;
		return music.current?.id === track.id;
	}

	/** Esittäjät näytetään, jos ne eroavat albumin esittäjästä (vierailijat, kokoelmat). */
	function performers(track: Item): string {
		const line = artistLine(track);
		return albumArtist && line === albumArtist ? '' : line;
	}
</script>

{#each groups as group (group.disc)}
	{#if group.disc}
		<h3 class="disc">{t.music.disc(group.disc)}</h3>
	{/if}
	<ol class="tracks" class:covers={showCover} class:albums={showAlbum}>
		{#each group.rows as { track, i } (`${i}-${track.id}`)}
			{@const current = isCurrent(track, i)}
			{@const who = performers(track)}
			<li>
				<button type="button" class="track" class:current aria-current={current ? 'true' : undefined} onclick={() => onplay(i)}>
					<span class="num" aria-hidden="true">
						{#if current}
							<span class="bars" class:still={!music.playing}><i></i><i></i><i></i></span>
						{:else if !showCover}
							<!-- Raitanumero kuuluu albumiin; jonossa ja haussa kansi riittää. -->
							{track.indexNumber ?? i + 1}
						{/if}
					</span>
					{#if showCover}
						<span class="cover">
							{#if track.images.poster}<img src={sized(track.images.poster, 64)} alt="" loading="lazy" decoding="async" />{/if}
						</span>
					{/if}
					<span class="main">
						<span class="title">{track.name}</span>
						{#if who}<span class="who">{who}</span>{/if}
					</span>
					{#if showAlbum}
						<span class="album">{track.album ?? ''}</span>
					{/if}
					<span class="dur">{track.runtimeTicks ? clock(track.runtimeTicks / TICKS) : ''}</span>
				</button>
			</li>
		{/each}
	</ol>
{/each}

<style>
	.disc {
		font-size: var(--fs-s);
		font-weight: 650;
		color: var(--frost);
		margin: 1.6rem 0 0.4rem;
		padding-left: 0.9rem;
	}

	.disc:first-child {
		margin-top: 0;
	}

	.tracks {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
	}

	.track {
		display: grid;
		grid-template-columns: 2.2rem minmax(0, 1fr) auto;
		align-items: center;
		gap: 0.9rem;
		width: 100%;
		min-height: 3.4rem;
		padding: 0.45rem 0.9rem;
		border: 0;
		border-radius: 8px;
		background: none;
		text-align: left;
		cursor: pointer;
	}

	.covers .track {
		grid-template-columns: 2.2rem 2.6rem minmax(0, 1fr) auto;
	}

	.albums .track {
		grid-template-columns: 2.2rem minmax(0, 1fr) minmax(0, 0.7fr) auto;
	}

	.covers.albums .track {
		grid-template-columns: 2.2rem 2.6rem minmax(0, 1fr) minmax(0, 0.7fr) auto;
	}

	.track:hover {
		background: var(--night-1);
	}

	.track:focus-visible {
		outline-offset: -2px;
		background: var(--night-2);
	}

	/* Tasavälinumerot vain numeroihin: tnum leventää myös pilkun nimissä. */
	.num,
	.dur {
		font-variant-numeric: tabular-nums;
	}

	.num {
		color: var(--mist);
		text-align: right;
		font-size: var(--fs-s);
	}

	.cover {
		width: 2.6rem;
		height: 2.6rem;
		border-radius: 4px;
		overflow: hidden;
		background: var(--night-2);
	}

	.cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.main {
		display: grid;
		min-width: 0;
	}

	.title,
	.who,
	.album {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.title {
		font-weight: 550;
	}

	.current .title {
		color: var(--sun);
	}

	.who,
	.album {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.dur {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	/* Soiva kappale: kolme palkkia, pysähtyy tauolla. */
	.bars {
		display: inline-flex;
		align-items: end;
		gap: 2px;
		height: 0.95rem;
	}

	.bars i {
		width: 3px;
		height: 100%;
		border-radius: 1px;
		background: var(--sun);
		transform-origin: bottom;
		animation: bar 0.9s ease-in-out infinite alternate;
	}

	.bars i:nth-child(2) {
		animation-delay: -0.3s;
	}

	.bars i:nth-child(3) {
		animation-delay: -0.6s;
	}

	.bars.still i {
		animation-play-state: paused;
	}

	@keyframes bar {
		from {
			transform: scaleY(0.25);
		}
		to {
			transform: scaleY(1);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.bars i {
			animation: none;
			transform: scaleY(0.7);
		}
	}

	@media (max-width: 720px) {
		.albums .track {
			grid-template-columns: 2.2rem minmax(0, 1fr) auto;
		}
		.covers.albums .track {
			grid-template-columns: 2.2rem 2.6rem minmax(0, 1fr) auto;
		}
		.album {
			display: none;
		}
	}
</style>
