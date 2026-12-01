<script lang="ts">
	// Vaalea kuori (J3): käyttöönotto, kirjautuminen ja kutsu. Tunturit haaleasti alareunassa, valkoinen
	// tilapalkki mobiilissa (theme-color), valinnainen kielivalikko oikeassa yläkulmassa.
	import type { Snippet } from 'svelte';
	import { onMount } from 'svelte';
	import '$lib/styles/vaalea.css';
	import KieliValinta from './KieliValinta.svelte';

	let { children, kieli = false }: { children: Snippet; kieli?: boolean } = $props();

	onMount(() => {
		const meta = document.querySelector('meta[name="theme-color"]');
		const before = meta?.getAttribute('content') ?? null;
		meta?.setAttribute('content', '#ffffff');
		return () => {
			if (meta && before) meta.setAttribute('content', before);
		};
	});
</script>

<div class="vaalea">
	<!-- Hillityt valot (0.3.1) ja tunturit: kolme siluettikerrosta, hyvin matala kontrasti. -->
	<div class="vaalea-valot" aria-hidden="true"><span class="v1"></span><span class="v2"></span><span class="v3"></span></div>
	<!-- Tunturit: kolme siluettikerrosta, hyvin matala kontrasti. -->
	<svg class="vaalea-tunturit" viewBox="0 0 1440 420" preserveAspectRatio="xMidYMax slice" aria-hidden="true">
		<path d="M0 320 C120 300 200 230 330 240 C430 248 470 300 560 290 C660 278 720 200 840 210 C960 220 1010 290 1120 280 C1230 270 1290 220 1440 250 L1440 420 L0 420 Z" fill="currentColor" opacity="0.05" />
		<path d="M0 360 C150 350 230 300 360 310 C470 318 520 360 640 350 C760 340 830 280 950 290 C1070 300 1120 350 1240 345 C1330 341 1380 320 1440 330 L1440 420 L0 420 Z" fill="currentColor" opacity="0.07" />
		<path d="M0 395 C200 385 300 365 440 372 C580 379 660 400 800 392 C940 384 1060 360 1200 368 C1320 375 1380 388 1440 390 L1440 420 L0 420 Z" fill="currentColor" opacity="0.1" />
	</svg>
	{#if kieli}<div class="vaalea-kieli"><KieliValinta compact /></div>{/if}
	<div class="vaalea-sisalto">{@render children()}</div>
</div>
