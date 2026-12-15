<script lang="ts">
	import { get } from '$lib/api';
	import { t } from '$lib/i18n';
	import { catalog } from '$lib/catalog.svelte';
	import { session } from '$lib/session.svelte';
	import type { GameItem, HomeResponse, HomeRow, Item, Kuva, KuvaRiviKohde } from '$lib/types';
	import KuvaKatselin from '$lib/components/KuvaKatselin.svelte';
	import KuvaKortti from '$lib/components/KuvaKortti.svelte';
	import AlbumCard from '$lib/components/AlbumCard.svelte';
	import GameCard from '$lib/components/GameCard.svelte';
	import EtusivuSuoraTv from '$lib/components/EtusivuSuoraTv.svelte';
	import Hero from '$lib/components/Hero.svelte';
	import KirjastoRuudut from '$lib/components/KirjastoRuudut.svelte';
	import { ulkoasu } from '$lib/ulkoasu.svelte';
	import Poster from '$lib/components/Poster.svelte';
	import Row from '$lib/components/Row.svelte';
	import { yksityinen } from '$lib/yksityinen.svelte';
	import Services from '$lib/components/Services.svelte';
	import Thumb from '$lib/components/Thumb.svelte';
	import WishNotices from '$lib/components/WishNotices.svelte';

	let heroes = $state<Item[]>([]);
	let rows = $state<HomeRow[]>([]);
	let custom = $state(false);
	let hidden = $state<NonNullable<HomeResponse['hidden']>>([]);
	let status = $state<'loading' | 'ready' | 'error'>('loading');
	// 1.10: kuvarivin katselin (rivin kuvat).
	let kuvaAuki = $state<{ kuvat: Kuva[]; index: number } | null>(null);

	function avaaKuva(row: HomeRow, i: number): void {
		const kuvat: Kuva[] = (row.items as unknown as KuvaRiviKohde[]).map((k) => ({
			id: k.id,
			video: k.video,
			pvm: k.date,
			suhde: k.ratio,
			kesto: null,
			suosikki: false
		}));
		kuvaAuki = { kuvat, index: i };
	}

	const profileId = $derived(session.me?.profile?.id);
	const engineReady = $derived(session.me?.engine.ready ?? false);

	async function load(): Promise<void> {
		status = 'loading';
		try {
			const r = await get<HomeResponse>('/api/home');
			heroes = r.heroes ?? (r.hero ? [r.hero] : []);
			rows = r.rows;
			custom = r.custom ?? false;
			hidden = r.hidden ?? [];
			status = 'ready';
		} catch {
			status = 'error';
		}
	}

	$effect(() => {
		if (profileId && engineReady) load();
	});

	// beta.43: rivien järjestys ja tyypit tulevat ytimestä profiilin määrityksen mukaan
	// (Asetukset → Yleiset → Etusivu). Palvelut on nyt rivi muiden joukossa; jos ydin ei lähetä
	// `services`-riviä eikä profiililla ole omaa määritystä (vanha ydin), Palvelut näytetään kuten ennen.
	const hasServices = $derived(rows.some((r) => r.kind === 'services'));
	// 0.9.0: yksityisessä näkymässä ei palveluita (vain yksityiset kirjastot).
	const servicesFallback = $derived(!hasServices && !custom && !yksityinen.paalla);
	// beta.43.1: jos profiili on valinnut Oma lista -rivin mutta lista on tyhjä, kerrotaan miten se täyttyy.
	const favoritesEmpty = $derived(custom && hidden.some((h) => h.row.kind === 'favorites' && h.reason === 'empty'));

	function rowTitle(row: HomeRow): string {
		if (row.kind === 'resume') return t.home.resume;
		if (row.kind === 'nextup') return t.home.nextUp;
		if (row.kind === 'favorites') return t.home.favorites;
		if (row.kind === 'random') return t.etusivu.randomTitle[row.type ?? 'movie'];
		if (row.kind === 'unplayed') return t.etusivu.unplayedTitle[row.type ?? 'movie'];
		if (row.kind === 'games') return t.etusivu.gameLists[row.list ?? 'latest'];
		if (row.kind === 'uutuudet') return t.uutuudet.rivi;
		if (row.kind === 'sinulle') return t.suositukset.sinulle;
		if (row.kind === 'koska' && row.seed)
			return row.seed.syy === 'katsoit' ? t.suositukset.koskaKatsoit(row.seed.name) : t.suositukset.koskaTykkasit(row.seed.name);
		return row.title ?? '';
	}

	/** Lajityyppi-, satunnais- ja katsomattomat-rivin "Näytä kaikki" -linkki kirjastonäkymään samoilla rajauksilla. */
	function rowHref(row: HomeRow): string | undefined {
		if (row.kind === 'latest') return `/kirjasto/${row.libraryId}`;
		const lib = catalogLibrary(row.type ?? 'movie');
		if (!lib) return undefined;
		const q = new URLSearchParams();
		if (row.kind === 'genre' && row.genre) q.set('genre', row.genre);
		if (row.kind === 'random') q.set('sort', 'random');
		if (row.kind === 'unplayed') q.set('unplayed', '1');
		const qs = q.toString();
		return `/kirjasto/${lib}${qs ? `?${qs}` : ''}`;
	}

	function catalogLibrary(type: 'movie' | 'series'): string | undefined {
		const want = type === 'movie' ? 'movies' : 'tvshows';
		return rows.find((r) => r.kind === 'latest' && r.libraryType === want)?.libraryId ?? catalog.libraries.find((l) => l.type === want)?.id;
	}
</script>

<svelte:head>
	<title>{session.appName}</title>
</svelte:head>

{#if status === 'error'}
	<div class="page top">
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={load}>{t.app.retry}</button>
	</div>
{:else if status === 'ready'}
	{#if heroes.length && ulkoasu.asettelu.nosto !== 'ei'}
		<Hero items={heroes} />
	{:else}
		<div class="no-hero" data-osa="ei-nostoa"></div>
	{/if}
	{#if ulkoasu.asettelu.kirjastoruudut && !yksityinen.paalla}
		<KirjastoRuudut />
	{/if}

	<WishNotices />

	{#if servicesFallback}
		<Services />
	{/if}

	{#each rows as row (row.id)}
		{#if row.kind === 'services'}
			<Services />
		{:else if row.kind === 'livetv'}
			<EtusivuSuoraTv channels={row.channels ?? []} />
		{:else if row.kind === 'games'}
			<!-- beta.44: pelit RomM:stä; kortti ja Näytä kaikki avaavat RomM:n uuteen välilehteen. -->
			<Row title={rowTitle(row)} href={row.moreUrl} external>
				{#each row.items as unknown as GameItem[] as game (game.id)}
					<GameCard {game} />
				{/each}
			</Row>
		{:else if row.kind === 'kuvat'}
			<!-- 1.10: kuvat Immichistä (pääprofiilille päivän muistot tai uusimmat, muille sallittujen albumien uusimmat). -->
			<Row title={row.memories ? t.kuvat.rivi.muistot : t.kuvat.rivi.uusimmat} href="/kuvat">
				{#each row.items as unknown as KuvaRiviKohde[] as kuva, i (kuva.id)}
					<KuvaKortti {kuva} onopen={() => avaaKuva(row, i)} />
				{/each}
			</Row>
		{:else if row.kind === 'latest' && row.libraryType === 'music'}
			<Row title={rowTitle(row)} href={`/kirjasto/${row.libraryId}`}>
				{#each row.items as item (item.id)}
					<AlbumCard {item} />
				{/each}
			</Row>
		{:else if row.kind === 'sinulle' || row.kind === 'koska'}
			<!-- 1.4: suositukset arvioiden ja katselun perusteella (vain tälle profiilille). -->
			<Row title={rowTitle(row)}>
				{#each row.items as item (item.id)}
					<Poster {item} />
				{/each}
			</Row>
		{:else if row.kind === 'uutuudet'}
			<!-- 1.3: katsomattomat uutuudet edellisen käynnin jälkeen (sarjoissa uusien jaksojen määrä). -->
			<Row title={rowTitle(row)}>
				{#each row.items as item (item.id)}
					<Poster {item} />
				{/each}
			</Row>
		{:else if row.kind === 'latest' || row.kind === 'genre' || row.kind === 'random' || row.kind === 'unplayed'}
			<Row title={rowTitle(row)} href={rowHref(row)}>
				{#each row.items as item (item.id)}
					<Poster {item} />
				{/each}
			</Row>
		{:else}
			<Row title={rowTitle(row)}>
				{#each row.items as item (item.id)}
					<Thumb {item} />
				{/each}
			</Row>
		{/if}
	{:else}
		<div class="page">
			<p class="notice">{t.home.empty}</p>
		</div>
	{/each}
	{#if favoritesEmpty}
		<section class="row hint" data-oma-lista-tyhja>
			<header><h2>{t.home.favorites}</h2></header>
			<p class="muted">{t.etusivu.favoritesEmpty}</p>
		</section>
	{/if}
	<!-- beta.59 (vaihtoehto C): etusivun muokkaus etusivulta, ei asetuksista. -->
	{#if session.me?.profile && !yksityinen.paalla}
		<p class="muokkaa"><a class="btn quiet" href="/etusivu" data-muokkaa-etusivua>{t.asetukset.etusivuMuokkaa}</a></p>
	{/if}
	<div class="end"></div>
{/if}

{#if kuvaAuki}
	<KuvaKatselin kuvat={kuvaAuki.kuvat} bind:index={kuvaAuki.index} onclose={() => (kuvaAuki = null)} />
{/if}

<style>
	.top {
		padding-top: 6rem;
		display: grid;
		gap: 1rem;
		justify-items: start;
	}

	.no-hero {
		height: 5.4rem;
	}

	.end {
		height: 4rem;
	}

	.muokkaa {
		margin-top: 2.4rem;
		padding: 0 var(--gutter);
	}

	.hint {
		margin-top: 2.2rem;
		padding: 0 var(--gutter);
	}

	.hint h2 {
		font-size: var(--fs-l);
		font-weight: 650;
		margin-bottom: 0.5rem;
	}
</style>
