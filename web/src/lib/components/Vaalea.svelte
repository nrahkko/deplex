<script lang="ts">
	// Vaalea kuori (J3): käyttöönotto, kirjautuminen ja kutsu. Tunturit haaleasti alareunassa, valinnainen
	// kielivalikko oikeassa yläkulmassa. 0.3.0 (päätös 1.12.2026): myös tumma ilme; kytkin Automaattinen /
	// Vaalea / Tumma, oletuksena automaattinen (seuraa laitteen asetusta). Valinta muistetaan tässä selaimessa.
	import type { Snippet } from 'svelte';
	import { onMount } from 'svelte';
	import '$lib/styles/vaalea.css';
	import { locale } from '$lib/i18n';
	import KieliValinta from './KieliValinta.svelte';

	let { children, kieli = false }: { children: Snippet; kieli?: boolean } = $props();

	type Tila = 'auto' | 'light' | 'dark';
	const AVAIN = 'deplex-vaalea-teema';
	const NIMET: Record<string, Record<Tila, string> & { label: string }> = {
		fi: { label: 'Ulkoasu', auto: 'Automaattinen', light: 'Vaalea', dark: 'Tumma' },
		en: { label: 'Appearance', auto: 'Automatic', light: 'Light', dark: 'Dark' },
		se: { label: 'Hábmi', auto: 'Automáhtalaš', light: 'Čuvges', dark: 'Sevdnjes' },
		sv: { label: 'Utseende', auto: 'Automatiskt', light: 'Ljust', dark: 'Mörkt' },
		nb: { label: 'Utseende', auto: 'Automatisk', light: 'Lyst', dark: 'Mørkt' },
		de: { label: 'Darstellung', auto: 'Automatisch', light: 'Hell', dark: 'Dunkel' },
		zh: { label: '外观', auto: '自动', light: '浅色', dark: '深色' }
	};
	const n = NIMET[locale] ?? NIMET.en;

	let tila = $state<Tila>('auto');
	let jarjestelmaTumma = $state(false);
	const tumma = $derived(tila === 'dark' || (tila === 'auto' && jarjestelmaTumma));

	function lue(): Tila {
		try {
			const v = localStorage.getItem(AVAIN);
			return v === 'light' || v === 'dark' ? v : 'auto';
		} catch {
			return 'auto';
		}
	}

	function valitse(t: Tila): void {
		tila = t;
		try {
			if (t === 'auto') localStorage.removeItem(AVAIN);
			else localStorage.setItem(AVAIN, t);
		} catch {
			/* ei tallennusta: valinta pysyy tämän sivun ajan */
		}
	}

	onMount(() => {
		tila = lue();
		const mq = window.matchMedia('(prefers-color-scheme: dark)');
		jarjestelmaTumma = mq.matches;
		const muutos = (e: MediaQueryListEvent) => (jarjestelmaTumma = e.matches);
		mq.addEventListener('change', muutos);
		const meta = document.querySelector('meta[name="theme-color"]');
		const before = meta?.getAttribute('content') ?? null;
		return () => {
			mq.removeEventListener('change', muutos);
			if (meta && before) meta.setAttribute('content', before);
		};
	});

	// Mobiilin tilapalkki samaa sävyä kuin sivu.
	$effect(() => {
		document.querySelector('meta[name="theme-color"]')?.setAttribute('content', tumma ? '#05070b' : '#ffffff');
	});
</script>

<div class="vaalea" class:tumma>
	<!-- Hillityt valot (0.3.0) ja tunturit: kolme siluettikerrosta, hyvin matala kontrasti. -->
	<div class="vaalea-valot" aria-hidden="true"><span class="v1"></span><span class="v2"></span><span class="v3"></span></div>
	<svg class="vaalea-tunturit" viewBox="0 0 1440 420" preserveAspectRatio="xMidYMax slice" aria-hidden="true">
		<path d="M0 320 C120 300 200 230 330 240 C430 248 470 300 560 290 C660 278 720 200 840 210 C960 220 1010 290 1120 280 C1230 270 1290 220 1440 250 L1440 420 L0 420 Z" fill="currentColor" opacity="0.05" />
		<path d="M0 360 C150 350 230 300 360 310 C470 318 520 360 640 350 C760 340 830 280 950 290 C1070 300 1120 350 1240 345 C1330 341 1380 320 1440 330 L1440 420 L0 420 Z" fill="currentColor" opacity="0.07" />
		<path d="M0 395 C200 385 300 365 440 372 C580 379 660 400 800 392 C940 384 1060 360 1200 368 C1320 375 1380 388 1440 390 L1440 420 L0 420 Z" fill="currentColor" opacity="0.1" />
	</svg>
	<div class="vaalea-yla">
		<div class="ulkoasu" role="group" aria-label={n.label} data-ulkoasu>
			<button type="button" aria-pressed={tila === 'auto'} title={n.auto} onclick={() => valitse('auto')} data-ulkoasu-valinta="auto">
				<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="12" cy="12" r="8.5" /><path d="M12 3.5a8.5 8.5 0 0 1 0 17Z" fill="currentColor" /></svg>
				<span>{n.auto}</span>
			</button>
			<button type="button" aria-pressed={tila === 'light'} title={n.light} onclick={() => valitse('light')} data-ulkoasu-valinta="light">
				<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="4" /><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" /></svg>
				<span>{n.light}</span>
			</button>
			<button type="button" aria-pressed={tila === 'dark'} title={n.dark} onclick={() => valitse('dark')} data-ulkoasu-valinta="dark">
				<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" /></svg>
				<span>{n.dark}</span>
			</button>
		</div>
		{#if kieli}<div class="vaalea-kieli"><KieliValinta compact /></div>{/if}
	</div>
	<div class="vaalea-sisalto">{@render children()}</div>
</div>
