<script lang="ts">
	import { channelMark } from '$lib/livetv.svelte';
	import { sized } from '$lib/api';

	// Kanavan tunnus. beta.24 (päätös 1.11.2026): kanavan logo, kun se on asetettu
	// (`livetv/logot/`, vaalea laatta), ja numero pienenä merkkinä kulmassa. Ilman logoa
	// kanavanumero suurena antiikvana ja lyhyt nimi sen alla, kuin vanhan lähetyksen
	// kanavatunnus kuvaruudun kulmassa. Jos logo ei lataudu, palataan numeroon.
	let {
		name,
		number,
		image = null,
		size = 'm'
	}: { name: string; number: string | null; image?: string | null; size?: 's' | 'm' | 'l' } = $props();

	let failed = $state(false);
	const src = $derived(image && !failed ? sized(image, size === 's' ? 120 : size === 'm' ? 160 : 200) : undefined);
</script>

{#if src}
	<span class={`mark logo ${size}`} aria-hidden="true">
		<img {src} alt="" loading="lazy" decoding="async" onerror={() => (failed = true)} />
		{#if number}<span class="badge">{number}</span>{/if}
	</span>
{:else}
	<span class={`mark ${size}`} aria-hidden="true">
		<!-- beta.27: omat kanavat 1000– (neljä numeroa): pienempi koko, jotta numero mahtuu laattaan. -->
		<span class="num title-font" class:long={(number ?? '').length >= 4}>{number ?? '·'}</span>
		<span class="nm">{channelMark(name)}</span>
	</span>
{/if}

<style>
	.mark {
		display: inline-grid;
		justify-items: center;
		align-content: center;
		gap: 0.1rem;
		flex: none;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: linear-gradient(160deg, var(--night-3), var(--night-1));
		color: var(--snow);
	}

	/* Logolaatan pohja on sama kuin kuvan (#F3F1EC), joten laatta jatkuu saumatta. */
	.logo {
		position: relative;
		overflow: hidden;
		background: #f3f1ec;
		border-color: transparent;
	}

	/* Logolaatta 16:9 (kuvan muoto), korkeus kuten numerotunnuksella. */
	.logo.s {
		width: 4.6rem;
	}

	.logo.m {
		width: 7.8rem;
	}

	.logo.l {
		width: 9.95rem;
	}

	@media (max-width: 640px) {
		.logo.l {
			width: 7.1rem;
			height: 4rem;
		}
	}

	.logo.s .badge {
		right: 0.12rem;
		bottom: 0.12rem;
		min-width: 1rem;
		padding: 0 0.22rem;
		font-size: 0.6rem;
	}

	.logo img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}

	.badge {
		position: absolute;
		right: 0.2rem;
		bottom: 0.2rem;
		min-width: 1.3rem;
		padding: 0.05rem 0.3rem;
		border-radius: 999px;
		background: rgb(12 15 20 / 0.82);
		color: var(--snow);
		font-size: 0.7rem;
		font-weight: 600;
		line-height: 1.2;
		text-align: center;
	}

	.num {
		line-height: 0.9;
		font-weight: 560;
	}

	.nm {
		font-size: 0.68rem;
		letter-spacing: 0.04em;
		color: var(--frost);
		white-space: nowrap;
	}

	.s {
		width: 2.6rem;
		height: 2.6rem;
	}

	.s .num {
		font-size: 1.15rem;
	}

	.s .nm {
		display: none;
	}

	.m {
		width: 4.4rem;
		height: 4.4rem;
	}

	.m .num {
		font-size: 1.9rem;
	}

	.l {
		width: 5.6rem;
		height: 5.6rem;
	}

	.l .num {
		font-size: 2.6rem;
	}
	/* Neljä numeroa (omat kanavat 1000–): noin 60 % koosta, mahtuu kaikkiin laattakokoihin. */
	.num.long {
		font-size: 0.6em;
	}

	.s .num.long {
		font-size: 0.7rem;
	}

	.m .num.long {
		font-size: 1.15rem;
	}

	.l .num.long {
		font-size: 1.55rem;
	}
</style>
