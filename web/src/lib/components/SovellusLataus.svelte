<script lang="ts">
	// 0.27.0: ladattavat sovellukset (Asetukset → Tämä laite → Sovellukset), kuten Media 1.16.0:ssa. Tunnistaa laitteen
	// ja ehdottaa sopivinta tiedostoa saman version julkaisusta; aina linkki julkaisusivulle, jolla ovat kaikki sovellukset.
	// 0.33.1 (päätös 13.12.2026): yksi Sovellukset-kortti. Ylimpänä tämä laite (ladattava sovellus, palvelimen oma
	// Android-paketti tai selaimen asennus), sen alla muut laitteet (ylläpitäjän linkit ja kaikki sovellukset).
	import { onMount, type Snippet } from 'svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import { tyopoyta } from '$lib/tyopoyta';
	import { android as androidSovellus } from '$lib/android';
	import { tunnista, ehdotus, julkaisusivu, type Laite, type Tiedosto } from '$lib/laitetunnistus';

	let {
		apk = undefined,
		selain = undefined,
		muut = undefined
	}: {
		/** Palvelimen oma Android-paketti tälle laitteelle: näytetään julkaisun tiedoston sijasta. */
		apk?: Snippet;
		/** Selaimen oma "asenna sovellukseksi" (tietokone). */
		selain?: Snippet;
		/** Muiden laitteiden lisärivit (ylläpitäjän linkit, ohje Android-pakettiin). */
		muut?: Snippet;
	} = $props();
	let laite = $state<Laite | null>(null);
	const omaSovellus = tyopoyta() ? 'tyopoyta' : androidSovellus() ? 'puhelin' : null;
	onMount(() => {
		tunnista().then((l) => (laite = l));
	});
	const tiedostot = $derived(laite ? ehdotus(laite, session.version) : []);
	const L = $derived(t.asetukset.lataus);

	function laitteenNimi(l: Laite): string {
		switch (l) {
			case 'mac-arm':
				return L.macArm;
			case 'mac-intel':
				return L.macIntel;
			case 'mac':
				return L.mac;
			case 'windows':
				return L.windows;
			case 'linux':
				return L.linux;
			case 'linux-arm':
				return L.linuxArm;
			case 'android':
				return L.android;
			case 'android-tv':
				return L.androidTv;
			case 'samsung-tv':
				return L.samsung;
			case 'sailfish':
				return L.sailfish;
			default:
				return '';
		}
	}
	function selite(l: Laite, x: Tiedosto): string {
		if (x.selite === 'deb') return L.deb;
		if (x.selite === 'appimage') return L.appimage;
		if (l.startsWith('mac')) return x.selite === 'x64' ? L.intel : x.selite === 'arm64' ? L.appleSiru : '';
		if (l === 'sailfish') return x.selite === 'armv7hl' ? L.bit32 : L.bit64;
		return '';
	}
	function ohje(l: Laite): string {
		if (l.startsWith('mac')) return L.ohjeMac;
		if (l === 'windows') return L.ohjeWindows;
		if (l === 'android') return L.ohjeAndroid;
		if (l === 'android-tv') return L.ohjeAndroidTv;
		if (l === 'samsung-tv') return L.ohjeSamsung;
		if (l === 'sailfish') return L.ohjeSailfish;
		return '';
	}
</script>

<section aria-labelledby="lataa-sovellus" data-sovelluslataus data-laite={laite ?? ''}>
	<h2 id="lataa-sovellus">{L.otsikko}</h2>
	<p class="muted">{L.kuvaus}</p>

	<h3 data-talle>{L.talle}{#if laite && !omaSovellus && laitteenNimi(laite)}: <span data-laite-nimi>{laitteenNimi(laite)}</span>{/if}</h3>
	{#if omaSovellus}
		<p data-oma-sovellus={omaSovellus}>{omaSovellus === 'tyopoyta' ? L.tyopoyta : L.puhelin}</p>
	{:else if apk}
		{@render apk()}
	{:else if laite}
		{#if tiedostot.length}
			<div class="row lataukset">
				{#each tiedostot as x, i (x.nimi)}
					<a class="btn" class:primary={i === 0} href={x.osoite} rel="noopener" data-lataa={x.nimi} title={x.nimi}>
						<Icon name="download" />{selite(laite, x) ? `${L.lataa}: ${selite(laite, x)}` : L.lataa}
					</a>
				{/each}
			</div>
			<p class="muted small">{L.versio(session.version ?? '')}{ohje(laite) ? ` ${ohje(laite)}` : ''}</p>
		{:else if laite === 'ios'}
			<p class="muted" data-ei-sovellusta>{L.ios}</p>
		{:else}
			<p class="muted" data-ei-sovellusta>{L.eiSovellusta}</p>
		{/if}
	{/if}
	{#if selain && !omaSovellus}{@render selain()}{/if}

	<h3 data-muut>{L.muut}</h3>
	{#if muut}{@render muut()}{/if}
	<p>
		<a href={julkaisusivu(session.version)} target="_blank" rel="noopener" data-kaikki-sovellukset>{L.kaikki} →</a>
	</p>
</section>

<style>
	.lataukset {
		flex-wrap: wrap;
		gap: 0.6rem;
	}
	h3 {
		margin: 1.2rem 0 0.5rem;
		font-size: 1rem;
	}
</style>
