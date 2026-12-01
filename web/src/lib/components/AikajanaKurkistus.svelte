<script lang="ts">
	import { clock } from '$lib/format';
	import type { Esikatselu } from '$lib/types';

	/** beta.49 (P-TRICKPLAY A): aikajanan esikatselu. Jellyfinin arkeista (sarakkeet × rivit kuvaa, kuva `intervalMs`
	 *  välein) näytetään kohtaa vastaava kuva ja aika; ilman kuvia pelkkä aika. `osuus` = kohta aikajanalla 0–1,
	 *  `leveys` = aikajanan leveys pikseleinä (kurkistus pysyy sen sisällä). */
	let { tiedot, aika, osuus, leveys }: { tiedot: Esikatselu | null; aika: number; osuus: number; leveys: number } = $props();

	/** Aikajanan nupin leveys (sama kuin soittimen tyylissä): nupin keskikohta liikkuu tämän verran kapeammalla alueella. */
	const NUPPI = 14;
	const haetut = new Set<string>();
	let oma = $state(0);

	const kuva = $derived.by(() => {
		if (!tiedot || tiedot.count < 1) return null;
		const t = tiedot;
		const n = Math.min(t.count - 1, Math.max(0, Math.floor((aika * 1000) / t.intervalMs)));
		const kpl = t.columns * t.rows;
		const arkki = Math.floor(n / kpl);
		const i = n % kpl;
		// Puhelimella pienempi: enintään 40 % aikajanasta, 120–280 px.
		const k = Math.min(1, Math.max(120, Math.min(280, leveys * 0.4)) / t.width);
		return {
			arkki,
			viimeinen: Math.floor((t.count - 1) / kpl),
			url: t.url.replace('{arkki}', String(arkki)),
			x: -(i % t.columns) * t.width,
			y: -Math.floor(i / t.columns) * t.height,
			w: t.width,
			h: t.height,
			k
		};
	});

	// Nykyinen ja seuraava arkki valmiiksi välimuistiin, jotta kuva ei välähdä tyhjänä arkin vaihtuessa.
	$effect(() => {
		const k = kuva;
		const t = tiedot;
		if (!k || !t) return;
		for (const a of [k.arkki, k.arkki + 1]) {
			const u = t.url.replace('{arkki}', String(a));
			if (a > k.viimeinen || haetut.has(u)) continue;
			haetut.add(u);
			new Image().src = u;
		}
	});

	const keski = $derived(NUPPI / 2 + osuus * Math.max(0, leveys - NUPPI));
	const vasen = $derived(Math.max(0, Math.min(Math.max(0, leveys - oma), keski - oma / 2)));
</script>

<div class="kurkistus" bind:clientWidth={oma} style:left={`${vasen}px`} aria-hidden="true" data-esikatselu data-aika={Math.floor(aika)}>
	{#if kuva}
		<div class="ruutu" style:width={`${Math.round(kuva.w * kuva.k)}px`} style:height={`${Math.round(kuva.h * kuva.k)}px`}>
			<div
				class="kuva"
				data-arkki={kuva.arkki}
				style:width={`${kuva.w}px`}
				style:height={`${kuva.h}px`}
				style:background-image={`url("${kuva.url}")`}
				style:background-position={`${kuva.x}px ${kuva.y}px`}
				style:transform={kuva.k === 1 ? undefined : `scale(${kuva.k})`}
			></div>
		</div>
	{/if}
	<span class="aika">{clock(aika)}</span>
</div>

<style>
	.kurkistus {
		position: absolute;
		z-index: 3;
		bottom: calc(100% + 0.4rem);
		display: grid;
		justify-items: center;
		gap: 0.3rem;
		pointer-events: none;
	}

	.ruutu {
		overflow: hidden;
		border-radius: 6px;
		background: #111;
		box-shadow:
			0 0 0 1px rgb(255 255 255 / 0.55),
			0 8px 24px rgb(0 0 0 / 0.55);
	}

	.kuva {
		transform-origin: 0 0;
		background-repeat: no-repeat;
	}

	.aika {
		padding: 0.12rem 0.55rem;
		border-radius: 999px;
		background: rgb(15 15 15 / 0.85);
		color: #fff;
		font-size: var(--fs-s);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
</style>
