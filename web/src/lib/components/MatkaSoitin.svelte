<script lang="ts">
	import { onMount } from 'svelte';
	import { t } from '$lib/i18n';
	import { matka, paikallinen, toistaSovelluksessa, videoTiedosto, type Lataus } from '$lib/matka.svelte';
	import { lopetaMpv } from '$lib/tyopoyta';
	import Icon from '$lib/components/Icon.svelte';

	// 1.15.0: ladatun elokuvan tai jakson toisto puhelimen muistista (ilman verkkoa). iPhonen oma soitin (koko ruutu,
	// tekstitysvalikko). Katselukohta tallentuu puhelimeen ja palautetaan palvelimelle, kun verkko palaa.
	let { lataus, onclose }: { lataus: Lataus; onclose: () => void } = $props();

	let video = $state<HTMLVideoElement>();
	let viimeksi = 0;
	let virhe = $state(false);

	/** 0.29.0: työpöytäsovelluksessa mpv toistaa tiedoston sovelluksen kansiosta; tämä näkymä vain odottaa. */
	let lopetus: (() => void) | null = null;

	/** Tekstitys näkyviin, kun sen kieli on käyttöliittymän kieli (lista on profiilin kielijärjestyksessä). */
	function kielena(k: string | null | undefined): boolean {
		const ui = (document.documentElement.lang || 'en').slice(0, 2);
		const koodit: Record<string, string[]> = { fi: ['fin', 'fi'], sv: ['swe', 'sv'], en: ['eng', 'en'], de: ['deu', 'ger', 'de'], nb: ['nor', 'nob', 'nb', 'no'], zh: ['zho', 'chi', 'zh'], se: ['sme', 'se'] };
		return !!k && (koodit[ui] ?? [ui]).includes(k.toLowerCase());
	}

	function talleta(loppu = false): void {
		if (!video) return;
		matka.kohta(lataus.avain, video.currentTime, loppu);
	}

	function sulje(): void {
		if (matka.natiivi) {
			lopetus?.();
			void lopetaMpv();
			void matka.synkronoi();
			onclose();
			return;
		}
		if (video && !video.ended) talleta();
		video?.pause();
		void matka.synkronoi();
		onclose();
	}

	onMount(() => {
		if (matka.natiivi) {
			toistaSovelluksessa(lataus.avain, onclose)
				.then((f) => (lopetus = f))
				.catch(() => (virhe = true));
			return () => lopetus?.();
		}
		const v = video;
		if (!v) return;
		const metatiedot = () => {
			const k = lataus.kohta;
			if (k > 30 && (!v.duration || k < v.duration - 60)) v.currentTime = k;
			// Tekstitykset: ensimmäinen näkyviin, jos se on käyttöliittymän kielellä (lista on profiilin kielijärjestyksessä).
			const raidat = Array.from(v.textTracks);
			raidat.forEach((r, i) => (r.mode = i === 0 && kielena(lataus.tekstit[0]?.kieli) ? 'showing' : 'disabled'));
			v.play().catch(() => {});
		};
		const aika = () => {
			if (Math.abs(v.currentTime - viimeksi) >= 5) {
				viimeksi = v.currentTime;
				talleta();
			}
		};
		const tauko = () => talleta();
		const loppu = () => talleta(true);
		const vika = () => (virhe = true);
		v.addEventListener('loadedmetadata', metatiedot);
		v.addEventListener('timeupdate', aika);
		v.addEventListener('pause', tauko);
		v.addEventListener('ended', loppu);
		v.addEventListener('error', vika);
		const nappi = (e: KeyboardEvent) => {
			if (e.key === 'Escape') sulje();
		};
		window.addEventListener('keydown', nappi);
		return () => {
			v.removeEventListener('loadedmetadata', metatiedot);
			v.removeEventListener('timeupdate', aika);
			v.removeEventListener('pause', tauko);
			v.removeEventListener('ended', loppu);
			v.removeEventListener('error', vika);
			window.removeEventListener('keydown', nappi);
		};
	});
</script>

<div class="soitin" role="dialog" aria-modal="true" aria-label={lataus.nimi} data-matka-soitin>
	<div class="ylapalkki">
		<button class="sulje" type="button" onclick={sulje} aria-label={t.matka.sulje} data-matka-sulje><Icon name="close" size="1.4em" /></button>
		<span class="nimi">{lataus.nimi}</span>
	</div>
	{#if matka.natiivi}
		<p class="mpv" data-matka-mpv>{t.matka.mpvSoi}</p>
	{:else}
	<!-- svelte-ignore a11y_media_has_caption -->
	<video bind:this={video} src={paikallinen(videoTiedosto(lataus))} controls playsinline preload="metadata" data-matka-video>
		{#each lataus.tekstit as tx (tx.tiedosto)}
			<track kind="subtitles" src={paikallinen(tx.tiedosto)} srclang={(tx.kieli ?? 'und').slice(0, 3)} label={tx.nimi} />
		{/each}
	</video>
	{/if}
	{#if virhe}
		<p class="virhe" role="alert">{t.matka.kadonnut}</p>
	{/if}
</div>

<style>
	.soitin {
		position: fixed;
		inset: 0;
		z-index: 1000;
		background: #000;
		display: grid;
		grid-template-rows: auto 1fr;
	}
	.ylapalkki {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: max(0.6rem, env(safe-area-inset-top)) 0.8rem 0.6rem;
		color: #fff;
	}
	.sulje {
		background: rgba(255, 255, 255, 0.12);
		color: #fff;
		border: 0;
		border-radius: 999px;
		width: 2.6rem;
		height: 2.6rem;
		display: grid;
		place-items: center;
	}
	.nimi {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	video {
		width: 100%;
		height: 100%;
		min-height: 0;
		background: #000;
	}
	.mpv {
		color: #fff;
		display: grid;
		place-items: center;
		margin: 0;
	}
	.virhe {
		position: absolute;
		bottom: 2rem;
		left: 1rem;
		right: 1rem;
		color: #fff;
		text-align: center;
	}
</style>
