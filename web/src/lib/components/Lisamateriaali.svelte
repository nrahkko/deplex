<script lang="ts">
	import { sized } from '$lib/api';
	import { runtime } from '$lib/format';
	import { t } from '$lib/i18n';
	import type { KirjastoLisa, YoutubeLisa } from '$lib/types';
	import Icon from './Icon.svelte';

	// 1.5: lisämateriaalin kortti kohteen sivulla. Kirjaston video avautuu Median soittimeen; YouTube-video avautuu
	// samaan ikkunaan kuin traileri (`onyoutube`). YouTube-kuva tulee ytimen kautta, joten sivun avaaminen ei vielä
	// näytä katsojan osoitetta Googlelle.
	let { lisa, onyoutube }: { lisa: KirjastoLisa | YoutubeLisa; onyoutube?: (v: YoutubeLisa) => void } = $props();

	const youtube = $derived('youtubeId' in lisa ? lisa : null);
	const kirjasto = $derived('youtubeId' in lisa ? null : lisa);
	const src = $derived(
		youtube ? youtube.kuva : kirjasto ? sized(kirjasto.images.poster ?? kirjasto.images.thumb ?? kirjasto.images.backdrop, 480) : null
	);
	const laji = $derived(t.item.extraKind[lisa.laji] ?? t.item.extraKind.muu);
	const kausi = $derived(kirjasto?.kausi != null ? t.item.season(kirjasto.kausi) : null);
	const kesto = $derived(runtime(kirjasto?.runtimeTicks));
	const progress = $derived(kirjasto?.userData?.progress ?? 0);
	let loaded = $state(false);
</script>

{#snippet sisalto()}
	<span class="art">
		{#if src}
			<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} />
		{:else}
			<span class="tyhja"><Icon name="trailer" size="2em" /></span>
		{/if}
		<span class="play"><Icon name="play" size="1.3em" /></span>
		{#if progress > 0.01}
			<span class="progress" style:--p={progress}></span>
		{/if}
	</span>
	<span class="name">{lisa.name}</span>
	<span class="sub">
		{#if youtube}<span class="yt">{t.item.youtube}</span>{/if}
		{#if kausi}<span>{kausi}</span>{/if}
		<span class="text">{laji}</span>
		{#if kesto}<span class="kesto">{kesto}</span>{/if}
	</span>
{/snippet}

{#if youtube}
	<button class="lisa" type="button" onclick={() => onyoutube?.(youtube)} aria-label={`${lisa.name} (${t.item.youtube}, ${laji})`} data-lisa-youtube={youtube.youtubeId}>
		{@render sisalto()}
	</button>
{:else if kirjasto}
	<a class="lisa" href={`/katso/${kirjasto.id}`} aria-label={`${t.item.watch}: ${lisa.name} (${laji})`} data-lisa-kirjasto={kirjasto.id}>
		{@render sisalto()}
	</a>
{/if}

<style>
	.lisa {
		display: grid;
		gap: 0.1rem;
		width: var(--thumb-w);
		flex: none;
		padding: 0;
		border: 0;
		border-radius: var(--radius);
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
		outline: none;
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

	.lisa:focus-visible .art {
		outline: var(--focus);
		outline-offset: 3px;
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

	.tyhja {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		color: var(--frost);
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

	.lisa:hover .play,
	.lisa:focus-visible .play {
		background: var(--sun);
		color: var(--sun-ink);
	}

	.lisa:hover .name {
		color: var(--sun);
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

	.yt {
		flex: none;
		color: var(--sun);
		font-weight: 600;
	}

	.kesto {
		flex: none;
		font-variant-numeric: tabular-nums;
	}
</style>
