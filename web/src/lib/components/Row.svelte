<script lang="ts">
	import type { Snippet } from 'svelte';
	import { t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	// beta.44: `external` = Näytä kaikki avautuu uuteen välilehteen (pelit RomM:ssä).
	let { title, href, external = false, children }: { title: string; href?: string; external?: boolean; children: Snippet } = $props();

	let track: HTMLDivElement;
	let canLeft = $state(false);
	let canRight = $state(false);

	function update() {
		if (!track) return;
		canLeft = track.scrollLeft > 4;
		canRight = track.scrollLeft + track.clientWidth < track.scrollWidth - 4;
	}

	function scrollBy(dir: number) {
		track.scrollBy({ left: dir * track.clientWidth * 0.85, behavior: 'smooth' });
	}

	$effect(() => {
		update();
		const ro = new ResizeObserver(update);
		ro.observe(track);
		return () => ro.disconnect();
	});
</script>

<section class="row" data-osa="rivi">
	<header>
		<h2>{title}</h2>
		{#if href}<a class="all" {href} target={external ? '_blank' : undefined} rel={external ? 'noopener noreferrer' : undefined}>{t.home.showAll}</a>{/if}
	</header>
	<div class="viewport">
		{#if canLeft}
			<button class="nudge left" type="button" tabindex="-1" aria-hidden="true" onclick={() => scrollBy(-1)}>
				<Icon name="chevronLeft" size="1.6em" />
			</button>
		{/if}
		<div class="track" bind:this={track} onscroll={update}>
			{@render children()}
		</div>
		{#if canRight}
			<button class="nudge right" type="button" tabindex="-1" aria-hidden="true" onclick={() => scrollBy(1)}>
				<Icon name="chevronRight" size="1.6em" />
			</button>
		{/if}
	</div>
</section>

<style>
	.row {
		margin-top: 2.2rem;
	}

	header {
		display: flex;
		align-items: baseline;
		gap: 1.2rem;
		padding: 0 var(--gutter);
		margin-bottom: 0.7rem;
	}

	h2 {
		font-size: var(--fs-l);
		font-weight: 650;
	}

	.all {
		font-size: var(--fs-s);
		color: var(--frost);
		border-radius: 4px;
	}

	.all:hover {
		color: var(--sun);
	}

	.viewport {
		position: relative;
	}

	.track {
		display: flex;
		gap: clamp(0.8rem, 1.2vw, 1.4rem);
		overflow-x: auto;
		overscroll-behavior-x: contain;
		scroll-snap-type: x proximity;
		scroll-padding-inline: var(--gutter);
		padding: 0.6rem var(--gutter) 0.8rem;
		scrollbar-width: none;
	}

	.track::-webkit-scrollbar {
		display: none;
	}

	.track > :global(*) {
		scroll-snap-align: start;
	}

	.nudge {
		position: absolute;
		top: 0;
		bottom: 3.5rem;
		z-index: 2;
		width: calc(var(--gutter) * 0.9);
		min-width: 2.6rem;
		border: 0;
		color: var(--snow);
		cursor: pointer;
		display: none;
	}

	.nudge.left {
		left: 0;
		background: linear-gradient(90deg, var(--night-0), transparent);
	}

	.nudge.right {
		right: 0;
		background: linear-gradient(270deg, var(--night-0), transparent);
	}

	@media (hover: hover) and (min-width: 720px) {
		.nudge {
			display: grid;
			place-items: center;
			opacity: 0;
			transition: opacity 0.15s var(--ease);
		}

		.viewport:hover .nudge {
			opacity: 1;
		}
	}
</style>
