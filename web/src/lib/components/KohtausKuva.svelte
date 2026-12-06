<script lang="ts">
	import type { Esikatselu } from '$lib/types';

	/** 1.5: kohtauksen pikkukuva aikajanan esikatselukuvista (sama arkkilaskenta kuin AikajanaKurkistuksessa).
	 *  `aika` = kohtauksen alku sekunteina, `leveys` = kuvan leveys pikseleinä. Ilman esikatselukuvia tyhjä ruutu. */
	let { tiedot, aika, leveys = 128 }: { tiedot: Esikatselu | null; aika: number; leveys?: number } = $props();

	const kuva = $derived.by(() => {
		if (!tiedot || tiedot.count < 1) return null;
		const t = tiedot;
		// Pieni siirto alun jälkeen: luvun ensimmäinen ruutu on usein musta tai siirtymä.
		const n = Math.min(t.count - 1, Math.max(0, Math.floor(((aika + 2) * 1000) / t.intervalMs)));
		const kpl = t.columns * t.rows;
		const i = n % kpl;
		return {
			url: t.url.replace('{arkki}', String(Math.floor(n / kpl))),
			x: -(i % t.columns) * t.width,
			y: -Math.floor(i / t.columns) * t.height,
			w: t.width,
			h: t.height,
			k: leveys / t.width
		};
	});
</script>

<span class="ruutu" style:width={`${leveys}px`} style:height={`${Math.round(kuva ? kuva.h * kuva.k : (leveys * 9) / 16)}px`} aria-hidden="true">
	{#if kuva}
		<span
			class="kuva"
			style:width={`${kuva.w}px`}
			style:height={`${kuva.h}px`}
			style:background-image={`url("${kuva.url}")`}
			style:background-position={`${kuva.x}px ${kuva.y}px`}
			style:transform={`scale(${kuva.k})`}
		></span>
	{/if}
</span>

<style>
	.ruutu {
		display: block;
		flex: none;
		overflow: hidden;
		border-radius: 6px;
		background: rgb(255 255 255 / 0.08);
	}

	.kuva {
		display: block;
		transform-origin: 0 0;
		background-repeat: no-repeat;
	}
</style>
