<script lang="ts">
	import { t } from '$lib/i18n';
	import type { KuvaRiviKohde } from '$lib/types';
	import Icon from './Icon.svelte';

	// 1.10: etusivun kuvarivin kortti. Leveys kuvan muodon mukaan (korkeus sama kuin julisteilla).
	let { kuva, onopen }: { kuva: KuvaRiviKohde; onopen: () => void } = $props();

	const suhde = $derived(Math.min(1.8, Math.max(0.6, kuva.ratio || 1)));
	let ladattu = $state(false);
</script>

<button type="button" class="kortti" style={`--suhde: ${suhde}`} onclick={onopen} data-kuvarivi-kuva={kuva.id} aria-label={kuva.video ? t.kuvat.katselin.video : t.kuvat.title}>
	<img src={kuva.image} alt="" loading="lazy" decoding="async" class:ladattu onload={() => (ladattu = true)} />
	{#if kuva.video}<span class="merkki oikea"><Icon name="play" size="0.9em" /></span>{/if}
	{#if kuva.yearsAgo}<span class="merkki vasen">{t.kuvat.vuottaSitten(kuva.yearsAgo)}</span>{/if}
</button>

<style>
	.kortti {
		flex: none;
		position: relative;
		height: calc(var(--poster-w) * 4 / 3);
		aspect-ratio: var(--suhde);
		border: 0;
		padding: 0;
		border-radius: var(--radius, 12px);
		overflow: hidden;
		background: var(--night-2, #1b2230);
		cursor: pointer;
		outline-offset: 3px;
	}

	img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0;
		transition: opacity 0.25s ease, transform 0.2s ease;
	}

	img.ladattu {
		opacity: 1;
	}

	.kortti:hover img,
	.kortti:focus-visible img {
		transform: scale(1.03);
	}

	.merkki {
		position: absolute;
		bottom: 0.45rem;
		display: inline-flex;
		align-items: center;
		padding: 0.15rem 0.55rem;
		border-radius: 999px;
		background: rgb(10 14 20 / 0.75);
		color: #fff;
		font-size: var(--fs-xs);
	}

	.oikea {
		right: 0.45rem;
	}

	.vasen {
		left: 0.45rem;
	}
</style>
