<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { t } from '$lib/i18n';
	import { kuvanAika, kuvaUrl, videoUrl } from '$lib/kuvat';
	import type { Kuva } from '$lib/types';
	import Icon from './Icon.svelte';

	// 1.10 (päätös 6.12.2026): kuvien katselin. Esikatselukuva (ei alkuperäistä), videot Immichin toistoversiona.
	// Näppäimet: ←/→ edellinen ja seuraava, välilyönti diaesitys, Esc sulkee. Puhelimella pyyhkäisy.
	// Diaesityksessä kuva vaihtuu 5 s välein; video toistetaan loppuun ennen seuraavaa.
	let {
		kuvat,
		index = $bindable(0),
		onclose,
		onlisaa,
		immichUrl = null
	}: {
		kuvat: Kuva[];
		index?: number;
		onclose: () => void;
		/** Kutsutaan, kun katselin lähestyy ladattujen kuvien loppua (aikajana hakee seuraavan kuukauden). */
		onlisaa?: () => void;
		/** Vain pääprofiilille: kuva avautuu Immichissä. */
		immichUrl?: string | null;
	} = $props();

	const DIA_MS = 5000;
	let dia = $state(false);
	let ladattu = $state(false);
	let virhe = $state(false);
	let suljeNappi = $state<HTMLButtonElement>();
	let ajastin: ReturnType<typeof setTimeout> | null = null;
	let alkuX: number | null = null;
	let edellinenFokus: Element | null = null;

	const kuva = $derived(kuvat[index]);
	const kuvaId = $derived(kuva?.id);

	function siirry(d: -1 | 1): void {
		if (!kuvat.length) return;
		const j = index + d;
		if (j < 0) return;
		if (j >= kuvat.length) {
			if (dia) index = 0;
			return;
		}
		index = j;
	}

	$effect(() => {
		// Kuva vaihtui: uusi lataus.
		void kuvaId;
		ladattu = false;
		virhe = false;
	});

	$effect(() => {
		// Esihaku seuraavalle; lisää aikajanalta loppua lähestyttäessä.
		const seuraava = kuvat[index + 1];
		if (seuraava && !seuraava.video) {
			const img = new Image();
			img.src = kuvaUrl(seuraava.id, 'iso');
		}
		if (onlisaa && index >= kuvat.length - 3) onlisaa();
	});

	$effect(() => {
		if (ajastin) clearTimeout(ajastin);
		ajastin = null;
		if (dia && kuva && !kuva.video && (ladattu || virhe)) {
			ajastin = setTimeout(() => siirry(1), DIA_MS);
		}
		return () => {
			if (ajastin) clearTimeout(ajastin);
		};
	});

	function nappain(e: KeyboardEvent): void {
		if (e.key === 'Escape') {
			e.preventDefault();
			onclose();
		} else if (e.key === 'ArrowRight') {
			e.preventDefault();
			siirry(1);
		} else if (e.key === 'ArrowLeft') {
			e.preventDefault();
			siirry(-1);
		} else if (e.key === ' ' && !(e.target instanceof HTMLVideoElement)) {
			e.preventDefault();
			dia = !dia;
		}
	}

	function alas(e: PointerEvent): void {
		if (e.pointerType !== 'mouse') alkuX = e.clientX;
	}

	function ylos(e: PointerEvent): void {
		if (alkuX === null) return;
		const dx = e.clientX - alkuX;
		alkuX = null;
		if (Math.abs(dx) > 50) siirry(dx < 0 ? 1 : -1);
	}

	onMount(() => {
		edellinenFokus = document.activeElement;
		document.body.style.overflow = 'hidden';
		tick().then(() => suljeNappi?.focus());
		return () => {
			document.body.style.overflow = '';
			if (edellinenFokus instanceof HTMLElement) edellinenFokus.focus();
		};
	});
</script>

<svelte:window onkeydown={nappain} />

<div class="katselin" role="dialog" tabindex="-1" aria-modal="true" aria-label={t.kuvat.title} data-katselin onpointerdown={alas} onpointerup={ylos}>
	<div class="yla">
		<span class="aika" data-katselin-aika>{kuva ? kuvanAika(kuva) : ''}</span>
		<span class="maara">{index + 1} / {kuvat.length}</span>
		<div class="napit">
			{#if immichUrl && kuva}
				<a class="nappi teksti" href={`${immichUrl}/photos/${kuva.id}`} target="_blank" rel="noopener noreferrer">{t.kuvat.avaaImmich}</a>
			{/if}
			<button class="nappi" type="button" onclick={() => (dia = !dia)} aria-pressed={dia} aria-label={dia ? t.kuvat.katselin.pysayta : t.kuvat.katselin.diaesitys} title={dia ? t.kuvat.katselin.pysayta : t.kuvat.katselin.diaesitys} data-diaesitys>
				<Icon name={dia ? 'pause' : 'play'} size="1.4em" />
			</button>
			<button class="nappi" type="button" bind:this={suljeNappi} onclick={onclose} aria-label={t.kuvat.katselin.sulje} title={t.kuvat.katselin.sulje} data-katselin-sulje>
				<Icon name="close" size="1.5em" />
			</button>
		</div>
	</div>

	<div class="lava">
		{#if kuva}
			{#key kuva.id}
				{#if kuva.video}
					<!-- svelte-ignore a11y_media_has_caption -->
					<video
						src={videoUrl(kuva.id)}
						poster={kuvaUrl(kuva.id, 'iso')}
						controls
						autoplay
						playsinline
						onended={() => dia && siirry(1)}
						onloadeddata={() => (ladattu = true)}
						data-katselin-video={kuva.id}
					></video>
				{:else}
					<img
						src={kuvaUrl(kuva.id, 'iso')}
						alt={kuvanAika(kuva)}
						class:ladattu
						onload={() => (ladattu = true)}
						onerror={() => (virhe = true)}
						data-katselin-kuva={kuva.id}
					/>
					{#if virhe}<p class="virhe">{t.kuvat.virhe}</p>{/if}
				{/if}
			{/key}
		{/if}
	</div>

	{#if index > 0}
		<button class="siirto vasen" type="button" onclick={() => siirry(-1)} aria-label={t.kuvat.katselin.edellinen} data-katselin-edellinen>
			<Icon name="chevronLeft" size="2em" />
		</button>
	{/if}
	{#if index < kuvat.length - 1}
		<button class="siirto oikea" type="button" onclick={() => siirry(1)} aria-label={t.kuvat.katselin.seuraava} data-katselin-seuraava>
			<Icon name="chevronRight" size="2em" />
		</button>
	{/if}
</div>

<style>
	.katselin {
		position: fixed;
		inset: 0;
		z-index: 200;
		background: #05070b;
		color: #fff;
		display: grid;
		grid-template-rows: auto 1fr;
		touch-action: pan-y;
	}

	.yla {
		display: flex;
		align-items: center;
		gap: 1rem;
		padding: 0.6rem max(0.8rem, env(safe-area-inset-right)) 0.6rem max(0.8rem, env(safe-area-inset-left));
		background: linear-gradient(rgb(0 0 0 / 0.7), transparent);
		position: relative;
		z-index: 2;
	}

	.aika {
		font-size: var(--fs-s);
	}

	.maara {
		font-size: var(--fs-xs);
		opacity: 0.7;
	}

	.napit {
		margin-left: auto;
		display: flex;
		gap: 0.4rem;
		align-items: center;
	}

	.nappi {
		background: rgb(255 255 255 / 0.1);
		border: 0;
		color: inherit;
		border-radius: 999px;
		min-width: 2.6rem;
		height: 2.6rem;
		display: inline-grid;
		place-items: center;
		cursor: pointer;
		text-decoration: none;
		font-size: var(--fs-s);
	}

	.nappi.teksti {
		padding: 0 0.9rem;
	}

	.nappi:hover,
	.nappi:focus-visible {
		background: rgb(255 255 255 / 0.22);
	}

	.lava {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
	}

	img,
	video {
		max-width: 100vw;
		max-height: 100dvh;
		object-fit: contain;
	}

	img {
		opacity: 0;
		transition: opacity 0.2s ease;
	}

	img.ladattu {
		opacity: 1;
	}

	.virhe {
		position: absolute;
		font-size: var(--fs-s);
		opacity: 0.8;
	}

	.siirto {
		position: absolute;
		top: 50%;
		transform: translateY(-50%);
		z-index: 2;
		width: 3.4rem;
		height: 3.4rem;
		border-radius: 999px;
		border: 0;
		background: rgb(0 0 0 / 0.45);
		color: #fff;
		display: grid;
		place-items: center;
		cursor: pointer;
	}

	.siirto:hover,
	.siirto:focus-visible {
		background: rgb(0 0 0 / 0.75);
	}

	.vasen {
		left: max(0.6rem, env(safe-area-inset-left));
	}

	.oikea {
		right: max(0.6rem, env(safe-area-inset-right));
	}

	@media (hover: none) {
		.siirto {
			display: none;
		}
	}
</style>
