<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { androidille } from '$lib/android';
	import LataaNappi from '$lib/components/LataaNappi.svelte';
	import { matka } from '$lib/matka.svelte';
	import { ApiError, del, get, post, sized } from '$lib/api';
	import { blurhashUrl } from '$lib/blurhash';
	import { bytes, clock, episodeCode, language, runtime, ticksToSeconds } from '$lib/format';
	import { dateLocale, t } from '$lib/i18n';
	import { lataaTiedostona } from '$lib/lataus';
	import { isResumable, pickEpisode } from '$lib/nextup';
	import { session } from '$lib/session.svelte';
	import { loadTekstitysTila, openTekstitys, type TekstitysTila } from '$lib/tekstitys.svelte';
	import type { Item, ItemDetail, Lisamateriaalit, MediaInfo, PuuttuvaJakso, PuuttuvatJaksot, Trailer, UserData, YoutubeLisa } from '$lib/types';
	import { versionLabel } from '$lib/versions';
	import Arviointi from '$lib/components/Arviointi.svelte';
	import CastButton from '$lib/components/CastButton.svelte';
	import Kuvaus from '$lib/components/Kuvaus.svelte';
	import TekoalyLisatieto from '$lib/components/TekoalyLisatieto.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Poster from '$lib/components/Poster.svelte';
	import RatingBadge from '$lib/components/RatingBadge.svelte';
	import Row from '$lib/components/Row.svelte';
	import TrailerDialog from '$lib/components/TrailerDialog.svelte';
	import Lisamateriaali from '$lib/components/Lisamateriaali.svelte';
	import TallenneTunnistus from '$lib/components/TallenneTunnistus.svelte';
	import TunnistusKorjaus from '$lib/components/TunnistusKorjaus.svelte';

	const id = $derived(page.params.id ?? '');

	let item = $state<ItemDetail | null>(null);
	let seasons = $state<Item[]>([]);
	let episodes = $state<Item[]>([]);
	let status = $state<'loading' | 'ready' | 'missing' | 'error'>('loading');
	let busy = $state(false);
	let loaded = $state(false);
	/** beta.18: traileri (ei lapsiprofiileille; palvelin päättää). */
	let trailer = $state<Trailer | null>(null);
	let trailerDialog = $state<TrailerDialog>();
	/** 1.5: lisämateriaalit (kirjasto ja YouTube; YouTube ei lapsiprofiileille, palvelin päättää). */
	let lisat = $state<Lisamateriaalit | null>(null);
	// 1.6: puuttuvat jaksot (Sonarr) ja niiden pyytäminen.
	let puuttuvat = $state<PuuttuvatJaksot | null>(null);
	let pyynto = $state<'idle' | 'busy' | 'done' | 'failed'>('idle');
	let lisaVideo = $state<YoutubeLisa | null>(null);
	let lisaDialog = $state<TrailerDialog>();
	const lisaKortit = $derived(lisat ? [...lisat.kirjasto, ...lisat.youtube] : []);
	async function avaaLisaVideo(v: YoutubeLisa): Promise<void> {
		lisaVideo = v;
		await tick();
		lisaDialog?.show();
	}
	/** beta.61: TV-tallenteen tunnistuksen korjaus. */
	let tunnistusDialog = $state<TallenneTunnistus>();
	/** 1.1: kirjaston elokuvan tai sarjan tunnistuksen korjaus (aikuisen profiili; palvelin päättää). */
	let korjausDialog = $state<TunnistusKorjaus>();
	let korjausVirhe = $state('');
	let korjausHidas = $state(false);
	let korjausKierros = 0;
	const KORJAUS_ODOTUS_MS = 180_000;
	const pvm = (iso: string): string => new Date(iso).toLocaleDateString(dateLocale, { day: 'numeric', month: 'numeric', year: 'numeric' });
	const nimiVuosi = (n: string | null, y: number | null): string => (y ? `${n ?? ''} (${y})` : (n ?? ''));
	/** Näytetään 30 vrk, sen jälkeen vain Väärä elokuva? -linkki. */
	const tuore = (iso: string): boolean => Date.now() - new Date(iso).getTime() < 30 * 86_400_000;

	/** Korjaus tai peruminen alkoi: seurataan, kunnes Jellyfin on valmis, sitten sivu uudelleen (uudet tiedot ja kuvat). */
	async function seuraaKorjausta(itemId: string): Promise<void> {
		const kierros = ++korjausKierros;
		korjausHidas = false;
		const loppu = Date.now() + KORJAUS_ODOTUS_MS;
		for (let ensimmainen = true; kierros === korjausKierros && itemId === id; ensimmainen = false) {
			if (!ensimmainen) await new Promise((r) => setTimeout(r, 3000));
			if (kierros !== korjausKierros || itemId !== id) return;
			try {
				const d = await get<ItemDetail>(`/api/items/${itemId}`);
				if (kierros !== korjausKierros || itemId !== id) return;
				if (d.tunnistus?.viimeisin?.tila !== 'kaynnissa') {
					await load(itemId);
					return;
				}
				if (item?.id === d.id) item = { ...item, tunnistus: d.tunnistus };
			} catch {
				/* yritetään uudelleen */
			}
			if (Date.now() > loppu) {
				korjausHidas = true;
				return;
			}
		}
	}

	async function peruKorjaus(): Promise<void> {
		const itemId = id;
		korjausVirhe = '';
		try {
			await del(`/api/items/${itemId}/tunnistus`);
			seuraaKorjausta(itemId);
		} catch (e) {
			korjausVirhe = e instanceof ApiError && e.status === 409 ? t.tunnistus.jo : t.tunnistus.perumisVirhe;
		}
	}

	/** beta.39: tekstitysten haku (aikuisprofiilit; palvelin päättää). */
	let subTila = $state<TekstitysTila | null>(null);

	$effect(() => {
		const it = item;
		if (it && (it.type === 'movie' || it.type === 'episode')) {
			loadTekstitysTila(it.id).then((s) => {
				if (item?.id === it.id) subTila = s;
			});
		} else {
			subTila = null;
		}
	});

	/** Tekstitysikkunan jälkeen päivitetään vain tekniset tiedot (sivu ei välky). */
	async function refreshMedia(): Promise<void> {
		const itemId = id;
		try {
			const detail = await get<ItemDetail>(`/api/items/${itemId}`);
			if (item && detail.id === item.id) item = { ...item, media: detail.media };
		} catch {
			/* sivu pysyy ennallaan */
		}
	}

	/** beta.50: Lataa tiedostona (aikuisprofiilit; palvelin päättää). */
	const canDownload = $derived(session.me?.profile?.kind !== 'child' && session.features.download);
	let dlBusy = $state(false);
	let dlMsg = $state<{ ok: boolean; text: string } | null>(null);
	async function download(itemId: string): Promise<void> {
		if (dlBusy) return;
		dlMsg = null;
		// 0.23.0: puhelinsovelluksessa lataus menee sovelluksen latauksiin (katselu ilman verkkoa).
		if (androidille({ t: 'lataa', id: itemId })) {
			dlMsg = { ok: true, text: t.item.downloadStarted };
			return;
		}
		dlBusy = true;
		try {
			await lataaTiedostona(itemId);
			dlMsg = { ok: true, text: t.item.downloadStarted };
		} catch {
			dlMsg = { ok: false, text: t.item.downloadFailed };
		} finally {
			dlBusy = false;
		}
	}

	const isSeries = $derived(item?.type === 'series');
	const seasonParam = $derived(page.url.searchParams.get('kausi'));
	const seasonId = $derived(seasonParam ?? pickEpisode(episodes)?.seasonId ?? seasons[0]?.id ?? null);
	const seasonEpisodes = $derived(episodes.filter((e) => e.seasonId === seasonId));
	const seasonNumber = $derived(seasons.find((s) => s.id === seasonId)?.indexNumber ?? null);
	type JaksoRivi = { avain: string; n: number; ep?: Item; puuttuva?: PuuttuvaJakso };
	/** Kauden jaksot ja puuttuvat jaksot numerojärjestyksessä (aukko näkyy omalla paikallaan). */
	const jaksoRivit = $derived.by((): JaksoRivi[] => {
		const omat: JaksoRivi[] = seasonEpisodes.map((ep, i) => ({ avain: ep.id, n: ep.indexNumber ?? 100000 + i, ep }));
		const aukot: JaksoRivi[] = (puuttuvat?.puuttuvat ?? [])
			.filter((p) => seasonNumber != null && p.kausi === seasonNumber)
			.map((p) => ({ avain: `p${p.kausi}-${p.jakso}`, n: p.jakso, puuttuva: p }));
		if (!aukot.length) return omat;
		// Vakaa lajittelu: kirjaston järjestys säilyy saman numeron sisällä.
		return [...omat, ...aukot].sort((a, b) => a.n - b.n);
	});
	const puuttuviaYhteensa = $derived(puuttuvat?.puuttuvat.length ?? 0);
	const target = $derived(isSeries ? pickEpisode(episodes) : (item ?? undefined));
	const resume = $derived(isResumable(target));

	// 0.26.0 (kuten Media 1.16.2): ääni- ja tekstitysvalikot Katso-napin vieressä. Valinta välittyy toistolle
	// osoitteessa (?aani=<raita>&teksti=<raita|-1>); tyhjä = oletus, jolloin ydin valitsee profiilin kielen mukaan.
	// Sarjan sivulla raidat ovat katsottavaksi valitun jakson raidat (haetaan erikseen).
	let valintaAani = $state('');
	let valintaTeksti = $state('');
	let jaksonMedia = $state<{ id: string; media: MediaInfo | null } | null>(null);
	const targetId = $derived(target?.id);
	const valintaMedia = $derived(isSeries ? (jaksonMedia && jaksonMedia.id === target?.id ? jaksonMedia.media : null) : (item?.media ?? null));
	const valintaAanet = $derived((valintaMedia?.audio ?? []).filter((a) => a.index != null));
	const valintaTekstit = $derived((valintaMedia?.subtitles ?? []).filter((s) => s.index != null));
	$effect(() => {
		const k = targetId;
		const sarja = isSeries;
		valintaAani = '';
		valintaTeksti = '';
		if (!k || !sarja) return;
		get<ItemDetail>(`/api/items/${k}`)
			.then((d) => {
				if (untrack(() => targetId) === k) jaksonMedia = { id: k, media: d.media };
			})
			.catch(() => {});
	});
	function toistoOsoite(alusta: boolean): string {
		const q = new URLSearchParams();
		if (alusta) q.set('alusta', '1');
		if (valintaAani !== '') q.set('aani', valintaAani);
		if (valintaTeksti !== '') q.set('teksti', valintaTeksti);
		const s = q.toString();
		return `/katso/${target!.id}${s ? `?${s}` : ''}`;
	}
	function aaniNimi(a: MediaInfo['audio'][number]): string {
		const laji = a.kind === 'descriptive' ? ` – ${t.player.audioDescriptive}` : a.kind === 'commentary' ? ` – ${t.player.audioCommentary}` : '';
		const tekn = [a.codec?.toUpperCase(), channels(a.channels)].filter(Boolean).join(' ');
		return [(language(a.language) ?? a.title ?? '–') + laji, tekn].filter(Boolean).join(', ');
	}
	function tekstiNimi(x: MediaInfo['subtitles'][number]): string {
		const kieli = language(x.language);
		const otsikko = x.title && x.title !== kieli ? x.title : null;
		return `${kieli ?? otsikko ?? '–'}${kieli && otsikko && !otsikko.toLowerCase().startsWith(kieli.toLowerCase()) ? ` (${otsikko})` : ''}${x.forced ? ` (${t.item.forcedTrack})` : ''}`;
	}
	const backdrop = $derived(item ? sized(item.images.backdrop, 1920) : undefined);
	const placeholder = $derived(item ? blurhashUrl(item.images.backdropHash, 32, 18) : undefined);
	const directors = $derived(item?.people?.filter((p) => p.type === 'Director') ?? []);
	const writers = $derived(item?.people?.filter((p) => p.type === 'Writer') ?? []);
	const cast = $derived(item?.people?.filter((p) => p.type === 'Actor' || p.type === 'GuestStar') ?? []);
	// 1.4.2 (päätös 5.12.2026): henkilölistoista näkyy aluksi kolme, loput napista. Neljää ei katkaista, koska
	// nappi yhden nimen takana olisi turha.
	const NAKYVAT = 3;
	let auki = $state({ ohjaus: false, kasikirjoitus: false, nayttelijat: false });
	function nakyvat<T>(lista: T[], avoin: boolean): T[] {
		return avoin || lista.length <= NAKYVAT + 1 ? lista : lista.slice(0, NAKYVAT);
	}
	let castNappi = $state<HTMLButtonElement | null>(null);
	async function vaihdaNayttelijat(): Promise<void> {
		auki.nayttelijat = !auki.nayttelijat;
		// Sulkiessa lista lyhenee napin yläpuolelta: pidetään nappi näkyvissä, ettei sivu hyppää ohi.
		if (!auki.nayttelijat) {
			await tick();
			castNappi?.scrollIntoView({ block: 'nearest' });
		}
	}

	async function load(itemId: string): Promise<void> {
		// Saman elokuvan toinen versio: sivu pysyy näkyvissä, kunnes uuden tiedot tulevat.
		// untrack: load() ajetaan efektissä, eikä sen kuulu riippua omasta tilastaan.
		const sibling = untrack(() => status === 'ready' && !!item?.versions?.some((v) => v.id === itemId));
		if (!sibling) {
			status = 'loading';
			loaded = false;
			auki = { ohjaus: false, kasikirjoitus: false, nayttelijat: false };
		}
		seasons = [];
		episodes = [];
		puuttuvat = null;
		pyynto = 'idle';
		if (!sibling) {
			trailer = null;
			lisat = null;
		}
		try {
			const detail = await get<ItemDetail>(`/api/items/${itemId}`);
			if (itemId !== id) return;
			// Musiikilla on omat näkymänsä.
			const musicPath =
				detail.type === 'album' ? `/albumi/${detail.id}` : detail.type === 'artist' ? `/esittaja/${detail.id}` : detail.type === 'track' && detail.albumId ? `/albumi/${detail.albumId}` : null;
			if (musicPath) {
				goto(musicPath, { replaceState: true });
				return;
			}
			item = detail;
			// 1.1: korjaus kesken (esim. sivu avattiin uudelleen): seurataan, kunnes valmis.
			if (detail.tunnistus?.viimeisin?.tila === 'kaynnissa') seuraaKorjausta(itemId);
			if ((detail.type === 'movie' || detail.type === 'series') && session.me?.profile?.kind !== 'child') {
				loadTrailer(itemId);
			}
			if ((detail.type === 'movie' || detail.type === 'series') && !sibling) loadLisat(itemId);
			if (detail.type === 'series') {
				const [s, e] = await Promise.all([
					get<{ items: Item[] }>(`/api/shows/${itemId}/seasons`),
					get<{ items: Item[] }>(`/api/shows/${itemId}/episodes`)
				]);
				if (itemId !== id) return;
				seasons = s.items;
				episodes = e.items;
				if (session.missingEpisodes) loadPuuttuvat(itemId);
			}
			status = 'ready';
		} catch (e) {
			status = e instanceof ApiError && (e.status === 404 || e.status === 400) ? 'missing' : 'error';
		}
	}

	async function loadLisat(itemId: string): Promise<void> {
		try {
			const r = await get<Lisamateriaalit>(`/api/items/${itemId}/lisamateriaalit`);
			if (itemId === id) lisat = r;
		} catch {
			/* lisämateriaalit ovat lisä: virhe ei näy käyttäjälle */
		}
	}

	async function loadPuuttuvat(itemId: string): Promise<void> {
		try {
			const r = await get<PuuttuvatJaksot>(`/api/shows/${itemId}/puuttuvat`);
			if (itemId === id) puuttuvat = r;
		} catch {
			/* puuttuvien jaksojen tieto on lisä: virhe ei näy käyttäjälle */
		}
	}

	async function pyydaPuuttuvat(): Promise<void> {
		if (!item || pyynto === 'busy') return;
		const itemId = item.id;
		pyynto = 'busy';
		try {
			await post(`/api/shows/${itemId}/puuttuvat`, {});
			if (itemId !== id) return;
			pyynto = 'done';
			await loadPuuttuvat(itemId);
		} catch (e) {
			if (itemId !== id) return;
			// 429 = joku ehti jo pyytää: haku on käynnissä, sama lopputulos.
			pyynto = e instanceof ApiError && e.status === 429 ? 'done' : 'failed';
		}
	}

	async function loadTrailer(itemId: string): Promise<void> {
		try {
			const r = await get<{ trailer: Trailer | null }>(`/api/items/${itemId}/trailer`);
			if (itemId === id) trailer = r.trailer;
		} catch {
			/* traileri on lisä: virhe ei näy käyttäjälle */
		}
	}

	// Vain profiilin vaihto lataa sivun uudelleen (0.39.0: ei muut istunnon päivitykset, esim. tekoälyn hyväksyntä).
	const profiiliId = $derived(session.me?.profile?.id);
	$effect(() => {
		void profiiliId;
		load(id);
	});

	function chooseSeason(sid: string): void {
		const url = new URL(page.url);
		url.searchParams.set('kausi', sid);
		goto(url, { replaceState: true, keepFocus: true, noScroll: true });
	}

	/** beta.17: Oma lista (profiilin Jellyfin-suosikki). */
	async function toggleFavorite(): Promise<void> {
		if (!item) return;
		busy = true;
		try {
			const on = item.userData?.favorite;
			const r = on ? await del<{ userData: UserData }>(`/api/items/${item.id}/favorite`) : await post<{ userData: UserData }>(`/api/items/${item.id}/favorite`);
			item.userData = { ...(item.userData ?? r.userData), favorite: r.userData.favorite };
		} finally {
			busy = false;
		}
	}

	// 1.18 (P4): jakson merkitseminen katsotuksi suoraan jaksolistasta.
	let epBusy = $state<string | null>(null);
	async function toggleEpPlayed(ep: Item): Promise<void> {
		if (epBusy) return;
		epBusy = ep.id;
		try {
			const r = ep.userData?.played
				? await del<{ userData: UserData }>(`/api/items/${ep.id}/played`)
				: await post<{ userData: UserData }>(`/api/items/${ep.id}/played`);
			episodes = episodes.map((e) => (e.id === ep.id ? { ...e, userData: r.userData } : e));
		} finally {
			epBusy = null;
		}
	}

	// 1.18 / 0.33.0 (P3): koko kauden lataus matkaversioina (katsottavaksi ilman verkkoa).
	const kaudenJaksot = $derived(episodes.filter((e) => e.seasonId === seasonId));
	let kausiBusy = $state(false);
	let kausiTila = $state<{ ok: boolean; text: string } | null>(null);
	async function lataaKausi(): Promise<void> {
		if (kausiBusy) return;
		kausiBusy = true;
		kausiTila = null;
		try {
			const uudet = kaudenJaksot.filter((e) => !matka.kohteelle(e.id));
			if (!uudet.length) {
				kausiTila = { ok: true, text: t.lataa.kausiJo };
				return;
			}
			let ok = 0;
			for (const ep of uudet) {
				try {
					await matka.lisaa(ep);
					ok += 1;
				} catch {
					/* lasketaan alla */
				}
			}
			kausiTila = ok === uudet.length ? { ok: true, text: t.lataa.kausiLisatty(ok) } : { ok: false, text: t.lataa.kausiOsa(ok, uudet.length) };
		} catch (e) {
			kausiTila = { ok: false, text: `${t.item.downloadFailed} ${String((e as Error)?.message ?? '')}`.trim() };
		} finally {
			kausiBusy = false;
		}
	}

	async function togglePlayed(): Promise<void> {
		if (!item) return;
		busy = true;
		try {
			const played = item.userData?.played;
			const r = played ? await del<{ userData: UserData }>(`/api/items/${item.id}/played`) : await post<{ userData: UserData }>(`/api/items/${item.id}/played`);
			item.userData = r.userData;
			if (isSeries) {
				const e = await get<{ items: Item[] }>(`/api/shows/${item.id}/episodes`);
				episodes = e.items;
			}
		} finally {
			busy = false;
		}
	}

	function watchLabel(): string {
		if (!target) return t.item.watch;
		const code = target.type === 'episode' && isSeries ? episodeCode(target.seasonNumber, target.indexNumber) : null;
		if (resume) return t.item.resume(clock(ticksToSeconds(target.userData?.positionTicks)));
		return code ? `${t.item.watch} ${code}` : t.item.watch;
	}

	function channels(n: number | null): string {
		if (!n) return '';
		return n === 6 ? '5.1' : n === 8 ? '7.1' : n === 2 ? 'stereo' : n === 1 ? 'mono' : `${n} kan.`;
	}

	function resolution(w: number, h: number): string {
		if (w >= 3800) return '4K';
		if (w >= 1900) return '1080p';
		if (w >= 1260) return '720p';
		return `${w}×${h}`;
	}
</script>

<svelte:head>
	<title>{item ? `${item.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

{#if status === 'missing'}
	<div class="page top">
		<p class="notice">{t.item.notFound}</p>
		<a class="btn" href="/">{t.nav.home}</a>
	</div>
{:else if status === 'error'}
	<div class="page top">
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={() => load(id)}>{t.app.retry}</button>
	</div>
{:else if item && status === 'ready'}
	<section class="head" aria-labelledby="otsikko">
		<div class="sky" style:background-image={placeholder ? `url(${placeholder})` : undefined}>
			{#if backdrop}
				<img src={backdrop} alt="" class:loaded onload={() => (loaded = true)} />
			{/if}
		</div>
		<div class="content">
			{#if item.type === 'episode' && item.seriesId}
				<a class="series-link" href={`/kohde/${item.seriesId}`}>{item.seriesName}</a>
			{/if}
			{#if item.images.logo && item.type !== 'episode'}
				<h1 id="otsikko" class="logo"><img src={sized(item.images.logo, 560)} alt={item.name} /></h1>
			{:else}
				<h1 id="otsikko" class="title-font">
					{#if item.type === 'episode'}<span class="code">{episodeCode(item.seasonNumber, item.indexNumber)}</span>{/if}
					{item.name}
				</h1>
			{/if}
			{#if item.originalTitle && item.originalTitle !== item.name}
				<p class="original">{item.originalTitle}</p>
			{/if}
			<p class="meta">
				{#if item.year}<span>{item.year}{#if isSeries && item.endDate && new Date(item.endDate).getFullYear() !== item.year}–{new Date(item.endDate).getFullYear()}{/if}</span>{/if}
				<RatingBadge rating={item.officialRating} />
				{#if !isSeries && runtime(item.runtimeTicks)}<span>{runtime(item.runtimeTicks)}</span>{/if}
				{#if isSeries && seasons.length}<span>{t.item.seasonCount(seasons.filter((s) => s.indexNumber !== 0).length)}</span>{/if}
				{#if item.genres?.length}<span>{item.genres.slice(0, 3).join(', ')}</span>{/if}
			</p>
			{#if item.tallenne}
				<p class="tallenne" data-tallenne={item.tallenne.tila}>
					<span class="merkki">{t.tallenne.merkinta}</span>
					{#if item.tallenne.alkuperainen !== item.name}<span class="muted">{t.tallenne.alkuperainen(item.tallenne.alkuperainen)}</span>{/if}
					{#if item.tallenne.voiKorjata}
						<button class="linkki" type="button" onclick={() => tunnistusDialog?.show()} data-tunnistus-avaa>
							{item.tallenne.tila === 'auto' || item.tallenne.tila === 'kasin' ? t.tallenne.vaihda : t.tallenne.tunnista}
						</button>
					{/if}
				</p>
			{/if}
			{#if item.tunnistus}
				{@const k = item.tunnistus.viimeisin}
				<p class="tallenne korjaus" data-tunnistus-tila={k?.tila ?? 'ei'}>
					{#if k?.tila === 'kaynnissa'}
						<span class="muted" role="status">{k.peruminen ? t.tunnistus.peruttaessa : t.tunnistus.kaynnissa}</span>
						{#if korjausHidas}<span class="muted">{t.tunnistus.hidas}</span>{/if}
					{:else if k && k.tila === 'epaonnistui'}
						<span class="err" role="alert">{k.peruminen ? t.tunnistus.perumisVirhe : t.tunnistus.virhe}</span>
					{:else if k && !k.peruminen && !k.peruttu && tuore(k.aika)}
						<span class="muted" data-tunnistus-korjattu>{t.tunnistus.korjattu(pvm(k.aika), k.tekija, nimiVuosi(k.vanhaNimi, k.vanhaVuosi))}</span>
					{:else if k && k.peruminen && tuore(k.aika)}
						<span class="muted" data-tunnistus-peruttu>{t.tunnistus.peruttu(pvm(k.aika), k.tekija)}</span>
					{/if}
					{#if k?.voiPerua && (k.tila === 'epaonnistui' || tuore(k.aika))}
						<button class="linkki" type="button" onclick={peruKorjaus} data-korjaus-peru>{t.tunnistus.peru}</button>
					{/if}
					{#if item.tunnistus.voiKorjata && k?.tila !== 'kaynnissa'}
						<button class="linkki" type="button" onclick={() => korjausDialog?.show()} data-korjaus-avaa>
							{item.type === 'series' ? t.tunnistus.vaaraSarja : t.tunnistus.vaaraElokuva}
						</button>
					{/if}
					{#if korjausVirhe}<span class="err" role="alert">{korjausVirhe}</span>{/if}
				</p>
			{/if}
			{#if item.tagline}<p class="tagline title-font">{item.tagline}</p>{/if}
			{#if item.overview}<Kuvaus text={item.overview} />{/if}
			{#if session.me?.aiChat?.info && (item.type === 'movie' || item.type === 'series' || item.type === 'episode' || item.type === 'season')}<TekoalyLisatieto itemId={item.id} />{/if}

			{#if item.versions && item.versions.length > 1}
				<nav class="versions" aria-label={t.item.versions}>
					<span class="vtitle">{t.item.versions}</span>
					<ul>
						{#each item.versions as v (v.id)}
							<li>
								<a
									class="vchip"
									class:on={v.current}
									href={`/kohde/${v.id}`}
									aria-current={v.current ? 'true' : undefined}
									data-sveltekit-replacestate
									data-sveltekit-noscroll
									title={v.hint ?? undefined}
								>
									<span class="vl">{versionLabel(v)}</span>
									{#if v.hint}<span class="vh">{v.hint}</span>{/if}
								</a>
							</li>
						{/each}
					</ul>
				</nav>
			{/if}

			<!-- 1.18 / 0.33.0 (M2): kolme riviä: katselu, ääni ja tekstitys, pienet toiminnot. -->
			<div class="actions" data-toiminnot>
				<div class="rivi paa">
					{#if target}
						<a class="btn primary" href={toistoOsoite(false)} data-autofocus>
							<Icon name="play" />{watchLabel()}
						</a>
						{#if resume}
							<a class="btn" href={toistoOsoite(true)}>{t.item.fromStart}</a>
						{/if}
						<CastButton
							variant="button"
							body={() => ({ itemId: target!.id, startTicks: resume ? (target!.userData?.positionTicks ?? 0) : 0 })}
						/>
					{/if}
					{#if trailer}
						<button class="btn quiet" type="button" onclick={() => trailerDialog?.show()} data-trailer>
							<Icon name="trailer" />{t.item.trailer}
						</button>
					{/if}
				</div>
				{#if target && (valintaAanet.length >= 2 || valintaTekstit.length >= 1)}
					<div class="rivi valinnat">
						{#if valintaAanet.length >= 2}
							<label class="raitavalinta">
								<span>{t.item.audio}</span>
								<select class="input" bind:value={valintaAani} title={t.item.chooseAudio} data-raitavalinta="aani">
									<option value="">{t.item.trackDefault}</option>
									{#each valintaAanet as a (a.index)}
										<option value={String(a.index)}>{aaniNimi(a)}</option>
									{/each}
								</select>
							</label>
						{/if}
						{#if valintaTekstit.length >= 1}
							<label class="raitavalinta">
								<span>{t.item.subtitles}</span>
								<select class="input" bind:value={valintaTeksti} title={t.item.chooseSubtitles} data-raitavalinta="teksti">
									<option value="">{t.item.trackDefault}</option>
									<option value="-1">{t.item.noSubtitles}</option>
									{#each valintaTekstit as x (x.index)}
										<option value={String(x.index)}>{tekstiNimi(x)}</option>
									{/each}
								</select>
							</label>
						{/if}
					</div>
				{/if}
				<div class="rivi pienet" data-pienet>
					<button
						class="btn quiet tiivis fav"
						type="button"
						onclick={toggleFavorite}
						disabled={busy}
						aria-pressed={!!item.userData?.favorite}
						aria-label={item.userData?.favorite ? t.item.removeFavoriteLabel : t.item.addFavorite}
						title={item.userData?.favorite ? t.item.removeFavorite : t.item.addFavorite}
						data-favorite
					>
						<Icon name="heart" />{t.item.omaLista}
					</button>
					{#if (matka.sallittu || canDownload) && (item.type === 'movie' || item.type === 'episode')}
						<LataaNappi kohde={item} tiedosto={canDownload ? () => download(item!.id) : null} varattu={dlBusy} />
					{/if}
					<button
						class="btn quiet tiivis katsottu"
						type="button"
						onclick={togglePlayed}
						disabled={busy}
						aria-pressed={!!item.userData?.played}
						aria-label={item.userData?.played ? t.item.markUnplayed : t.item.markPlayed}
						title={item.userData?.played ? t.item.markUnplayed : t.item.markPlayed}
						data-katsottu
					>
						<Icon name="check" />{t.item.katsottu}
					</button>
					{#if item.omaArvio !== undefined}
						<!-- 1.4: oma arvio (vain elokuvat ja sarjat). 1.18: yksi Arvioi-painike, peukut sen alla. -->
						<Arviointi itemId={item.id} bind:arvo={item.omaArvio} tiivis />
					{/if}
				</div>
			</div>
			{#if dlMsg}
				<p class="dl-msg" class:err={!dlMsg.ok} role="status" data-lataus-viesti>{dlMsg.text}</p>
			{/if}
		</div>
		<div class="horizon" aria-hidden="true"></div>
	</section>

	{#if isSeries}
		<section class="page episodes" aria-labelledby="jaksot">
			<h2 id="jaksot" class="visually-hidden">{t.item.episodes}</h2>
			{#if seasons.length > 1}
				<div class="seasons" role="tablist" aria-label={t.item.seasons}>
					{#each seasons as s (s.id)}
						<button
							type="button"
							role="tab"
							aria-selected={s.id === seasonId}
							class:active={s.id === seasonId}
							onclick={() => chooseSeason(s.id)}
						>
							{s.indexNumber != null ? t.item.season(s.indexNumber) : s.name}
						</button>
					{/each}
				</div>
			{/if}
			{#if isSeries && kaudenJaksot.length > 0 && matka.sallittu}
				<!-- 1.18 / 0.33.0 (P3): koko kauden lataus matkaversioina. -->
				<div class="kausi-lataus">
					<button class="btn quiet pieni" type="button" onclick={lataaKausi} disabled={kausiBusy} data-lataa-kausi>
						<Icon name="download" />{t.lataa.kausi}
					</button>
					{#if kausiTila}<span class="kausi-tila" class:err={!kausiTila.ok} role="status" data-kausi-tila>{kausiTila.text}</span>{/if}
				</div>
			{/if}
			{#if puuttuvat?.tuettu && (puuttuviaYhteensa > 0 || puuttuvat.tulossa > 0)}
				<div class="puuttuvat" data-puuttuvat={puuttuviaYhteensa}>
					{#if puuttuviaYhteensa > 0}
						<p class="puuttuvat-otsikko"><Icon name="puuttuu" size="1.1em" />{t.item.missingCount(puuttuviaYhteensa)}</p>
						{#if pyynto === 'done' || puuttuvat.pyydetty}
							<p class="puuttuvat-tila" role="status" data-puuttuvat-pyydetty>{t.item.missingRequested}</p>
						{:else if puuttuvat.voiPyytaa}
							<button class="btn" type="button" onclick={pyydaPuuttuvat} disabled={pyynto === 'busy'} data-pyyda-puuttuvat>
								{t.item.missingRequest}
							</button>
						{/if}
						{#if pyynto === 'failed'}<p class="puuttuvat-tila virhe" role="alert">{t.item.missingRequestFailed}</p>{/if}
					{/if}
					{#if puuttuvat.tulossa > 0}
						<p class="puuttuvat-tulossa" data-puuttuvat-tulossa>{t.item.missingUpcoming(puuttuvat.tulossa, puuttuvat.seuraava ? pvm(puuttuvat.seuraava) : null)}</p>
					{/if}
				</div>
			{/if}
			<ol class="eps">
				{#each jaksoRivit as rivi (rivi.avain)}
					{#if rivi.puuttuva}
						{@const p = rivi.puuttuva}
						<li class="ep puuttuva" data-puuttuva-jakso={`${p.kausi}x${p.jakso}`}>
							<span class="still tyhja" aria-hidden="true"><Icon name={p.tila === 'ladataan' ? 'download' : 'puuttuu'} size="1.4em" /></span>
							<span class="ep-text">
								<span class="ep-title">
									<span class="num">{p.jakso}</span>
									<span class="name">{p.nimi || episodeCode(p.kausi, p.jakso)}</span>
								</span>
								<span class="ep-meta">
									<span class="puuttuva-merkki" class:latautuu={p.tila === 'ladataan'}>{p.tila === 'ladataan' ? t.item.missingDownloading : t.item.missingEpisode}</span>
									{#if p.esitetty}{t.item.missingAired(pvm(p.esitetty))}{/if}
								</span>
							</span>
						</li>
					{:else if rivi.ep}
					{@const ep = rivi.ep}
					{@const still = sized(ep.images.still ?? ep.images.thumb, 360)}
					{@const progress = ep.userData?.progress ?? 0}
					<li>
						<a class="ep" href={`/katso/${ep.id}`}>
							<span class="still">
								{#if still}<img src={still} alt="" loading="lazy" />{/if}
								<span class="play"><Icon name="play" size="1.2em" /></span>
								{#if progress > 0.01 && !ep.userData?.played}<span class="bar" style:--p={progress}></span>{/if}
							</span>
							<span class="ep-text">
								<span class="ep-title">
									<span class="num">{ep.indexNumber ?? ''}</span>
									<span class="name">{ep.name}</span>
									{#if ep.userData?.played}<span class="seen" role="img" aria-label={t.item.played}><Icon name="check" size="1em" /></span>{/if}
								</span>
								{#if ep.overview}<span class="ep-overview">{ep.overview}</span>{/if}
								{#if runtime(ep.runtimeTicks)}<span class="ep-meta">{runtime(ep.runtimeTicks)}</span>{/if}
							</span>
						</a>
						<!-- 1.18 / 0.33.0 (M3, P4): jakson painikkeet yhtenä ryhmänä: lataus ja katsottu. -->
						<div class="ep-napit" data-jakso-napit>
							{#if matka.sallittu || canDownload}
								<LataaNappi kohde={ep} pieni tiedosto={canDownload ? () => download(ep.id) : null} varattu={dlBusy} />
							{/if}
							<button
								class="ep-pyorea"
								type="button"
								onclick={() => toggleEpPlayed(ep)}
								disabled={epBusy === ep.id}
								aria-pressed={!!ep.userData?.played}
								aria-label={`${ep.userData?.played ? t.item.markUnplayed : t.item.markPlayed}: ${ep.name}`}
								title={ep.userData?.played ? t.item.markUnplayed : t.item.markPlayed}
								data-jakso-katsottu={ep.userData?.played ? '1' : '0'}
							>
								<Icon name="check" size="1.1em" />
							</button>
						</div>
					</li>
					{/if}
				{/each}
			</ol>
		</section>
	{/if}

	{#if directors.length || writers.length || cast.length || item.media}
		<section class="page facts">
			{#if directors.length || writers.length || cast.length || item.studios?.length}
				<dl>
					{#snippet nimet(lista: typeof directors, avain: 'ohjaus' | 'kasikirjoitus')}
						{@const naytetaan = nakyvat(lista, auki[avain])}
						{#each naytetaan as p, i (p.name + i)}{#if i > 0}{', '}{/if}{#if p.id}<a class="henkilolinkki" href={`/henkilo/${p.id}`} data-henkilo-linkki={p.id}>{p.name}</a>{:else}{p.name}{/if}{/each}{#if naytetaan.length < lista.length}{' '}<button
								type="button"
								class="lisaa-nimet"
								aria-expanded="false"
								data-henkilot-lisaa={avain}
								onclick={() => (auki[avain] = true)}>{t.item.peopleMore(lista.length - naytetaan.length)}</button
							>{/if}
					{/snippet}
					{#if directors.length}<div data-henkilot={'ohjaus'}><dt>{t.item.director}</dt><dd>{@render nimet(directors, 'ohjaus')}</dd></div>{/if}
					{#if writers.length}<div data-henkilot={'kasikirjoitus'}><dt>{t.item.writer}</dt><dd>{@render nimet(writers, 'kasikirjoitus')}</dd></div>{/if}
					{#if cast.length}
						<div class="cast" data-henkilot={'nayttelijat'}>
							<dt>{t.item.cast}</dt>
							<dd>
								<ul id="nayttelijat">
									{#each nakyvat(cast, auki.nayttelijat) as p (p.name + (p.role ?? ''))}
										<li>{#if p.id}<a class="person henkilolinkki" href={`/henkilo/${p.id}`} data-henkilo-linkki={p.id}>{p.name}</a>{:else}<span class="person">{p.name}</span>{/if}{#if p.role}<span class="role">{p.role}</span>{/if}</li>
									{/each}
								</ul>
								{#if cast.length > NAKYVAT + 1}
									<button
										bind:this={castNappi}
										type="button"
										class="btn quiet kaikki-nayttelijat"
										aria-expanded={auki.nayttelijat}
										aria-controls="nayttelijat"
										data-henkilot-lisaa={'nayttelijat'}
										onclick={vaihdaNayttelijat}
										>{auki.nayttelijat ? t.item.peopleLess : t.item.peopleAll(cast.length)}<Icon
											name={auki.nayttelijat ? 'chevronUp' : 'chevronDown'}
											size="1em"
										/></button
									>
								{/if}
							</dd>
						</div>
					{/if}
					{#if item.studios?.length}<div><dt>{t.item.studios}</dt><dd>{item.studios.join(', ')}</dd></div>{/if}
				</dl>
			{/if}
			{#if item.media && !isSeries}
				<dl class="tech" aria-label={t.item.technical}>
					{#if item.media.video}
						<div>
							<dt>{t.item.video}</dt>
							<dd>
								{resolution(item.media.video.width, item.media.video.height)}, {item.media.video.codec.toUpperCase()}{#if item.media.video.range && item.media.video.range !== 'SDR'}, {item.media.video.range}{/if}
							</dd>
						</div>
					{/if}
					{#if item.media.audio.length}
						<div>
							<dt>{t.item.audio}</dt>
							<dd data-raitamaara="aani">
								{#if item.media.audio.length === 1}
									<span class="track" data-laji={item.media.audio[0].kind ?? 'main'}>{aaniNimi(item.media.audio[0])}</span>
								{:else}
									<span class="track">{t.item.audioCount(item.media.audio.length)}</span>
								{/if}
							</dd>
						</div>
					{/if}
					{#if item.media.subtitles.length || subTila?.canAdd}
						<div>
							<dt>{t.item.subtitles}</dt>
							<dd>
								{#if item.media.subtitles.length === 1}
									<span class="track" data-raitamaara="teksti">{tekstiNimi(item.media.subtitles[0])}</span>
								{:else if item.media.subtitles.length > 1}
									<span class="track" data-raitamaara="teksti">{t.item.subtitleCount(item.media.subtitles.length)}</span>
								{/if}
								{#if subTila?.canAdd}
									<button
										type="button"
										class="sub-add"
										data-testid="tekstitys-nappi"
										onclick={() => openTekstitys(item!.id, item!.name, 'fin', () => refreshMedia())}>{t.tekstitys.button}</button
									>
								{/if}
							</dd>
						</div>
					{/if}
					{#if item.media.container}
						<div>
							<dt>{t.item.file}</dt>
							<dd>{item.media.container.toUpperCase()}{#if bytes(item.media.size)}, {bytes(item.media.size)}{/if}</dd>
						</div>
					{/if}
				</dl>
			{/if}
		</section>
	{/if}

	{#if lisaKortit.length}
		<div data-lisamateriaalit>
			<Row title={t.item.extras}>
				{#each lisaKortit as l ('youtubeId' in l ? `yt-${l.youtubeId}` : l.id)}
					<Lisamateriaali lisa={l} onyoutube={avaaLisaVideo} />
				{/each}
			</Row>
		</div>
	{/if}

	{#if item.collection?.length}
		<Row title={t.item.collection}>
			{#each item.collection as s (s.id)}
				<Poster item={s} />
			{/each}
		</Row>
	{/if}

	{#if item.similar.length}
		<Row title={t.item.similar}>
			{#each item.similar as s (s.id)}
				<Poster item={s} />
			{/each}
		</Row>
	{/if}
	<div class="end"></div>
	{#if trailer}
		<TrailerDialog bind:this={trailerDialog} {trailer} title={item.name} />
	{/if}
	{#if lisaVideo}
		<TrailerDialog bind:this={lisaDialog} trailer={lisaVideo} title={item.name} otsikko={lisaVideo.name} />
	{/if}
	{#if item.tallenne?.voiKorjata}
		<TallenneTunnistus bind:this={tunnistusDialog} itemId={item.id} nykyinen={item.tallenne.tmdbId} tila={item.tallenne.tila} laji={item.tallenne.laji} onvalmis={() => load(id)} />
	{/if}
	{#if item.tunnistus?.voiKorjata && (item.type === 'movie' || item.type === 'series')}
		<TunnistusKorjaus bind:this={korjausDialog} itemId={item.id} laji={item.type} onkaynnissa={() => seuraaKorjausta(id)} />
	{/if}
{/if}

<style>
	.tallenne {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.4rem 0.8rem;
		margin: 0;
		font-size: 0.9rem;
	}
	.tallenne .merkki {
		padding: 0.1rem 0.5rem;
		border: 1px solid var(--line);
		border-radius: 999px;
	}
	.korjaus {
		font-size: 0.85rem;
	}
	/* 1.2: henkilöt linkkeinä henkilösivulle. */
	.henkilolinkki {
		color: inherit;
		text-decoration: underline;
		text-decoration-color: color-mix(in srgb, currentColor 35%, transparent);
		text-underline-offset: 0.18em;
	}
	.henkilolinkki:hover,
	.henkilolinkki:focus-visible {
		color: var(--sun);
		text-decoration-color: currentColor;
	}
	.korjaus .err {
		color: var(--lingon);
	}
	.tallenne .linkki {
		padding: 0;
		border: 0;
		background: none;
		color: var(--sun);
		font: inherit;
		text-decoration: underline;
		cursor: pointer;
	}

	.top {
		padding-top: 6rem;
		display: grid;
		gap: 1rem;
		justify-items: start;
	}

	.head {
		position: relative;
		min-height: min(68vh, 46rem);
		display: grid;
		align-items: end;
		padding: 7rem var(--gutter) 2.6rem;
		isolation: isolate;
	}

	.sky {
		position: absolute;
		inset: 0;
		z-index: -2;
		background-color: var(--night-1);
		background-size: cover;
		background-position: center;
		overflow: hidden;
		mask-image: linear-gradient(180deg, #000 50%, transparent 100%);
	}

	.sky img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: center 25%;
		opacity: 0;
		transition: opacity 0.9s var(--ease);
	}

	.sky img.loaded {
		opacity: 1;
	}

	.sky::after {
		content: '';
		position: absolute;
		inset: 0;
		background:
			linear-gradient(90deg, var(--night-0) 0%, color-mix(in oklab, var(--night-0) 78%, transparent) 38%, transparent 75%),
			linear-gradient(0deg, var(--night-0) 0%, transparent 50%);
	}

	.content {
		max-width: 44rem;
		display: grid;
		gap: 0.8rem;
	}

	.series-link {
		color: var(--frost);
		font-weight: 600;
		justify-self: start;
		border-radius: 4px;
	}

	.series-link:hover {
		color: var(--sun);
	}

	h1 {
		font-size: var(--fs-3xl);
		line-height: 1.04;
		text-wrap: balance;
	}

	h1 .code {
		display: block;
		font-family: var(--font-ui);
		font-size: var(--fs-m);
		font-weight: 600;
		color: var(--frost);
		margin-bottom: 0.3rem;
		letter-spacing: 0;
	}

	.logo img {
		max-width: min(26rem, 80vw);
		max-height: 9rem;
		object-fit: contain;
		object-position: left bottom;
	}

	.original {
		color: var(--frost);
		font-style: italic;
	}

	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.35rem 1rem;
		color: var(--frost);
		font-weight: 550;
	}

	.tagline {
		font-size: var(--fs-l);
		font-style: italic;
		color: var(--snow);
	}

	.versions {
		display: grid;
		gap: 0.45rem;
		margin-top: 0.2rem;
	}

	.vtitle {
		color: var(--frost);
		font-size: var(--fs-xs);
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}

	.versions ul {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		list-style: none;
		margin: 0;
		padding: 0;
	}

	.vchip {
		display: grid;
		gap: 0.1rem;
		max-width: min(22rem, 100%);
		padding: 0.45rem 0.85rem;
		border-radius: 999px;
		border: 1px solid color-mix(in oklab, var(--snow) 22%, transparent);
		background: color-mix(in oklab, var(--night-0) 55%, transparent);
		color: var(--snow);
		font-size: var(--fs-s);
		text-decoration: none;
		line-height: 1.25;
	}

	.vchip:hover,
	.vchip:focus-visible {
		border-color: var(--sun);
	}

	.vchip.on {
		background: color-mix(in oklab, var(--sun) 22%, var(--night-0));
		border-color: var(--sun);
	}

	.vh {
		color: var(--frost);
		font-size: var(--fs-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.vchip:has(.vh) {
		border-radius: 0.9rem;
	}

	.actions {
		display: grid;
		gap: 0.7rem;
		margin-top: 0.5rem;
	}

	/* 1.18 / 0.33.0 (M2): toiminnot kolmella rivillä. */
	.rivi {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.7rem;
	}

	.rivi.pienet {
		gap: 0.5rem;
	}

	.rivi.pienet :global(.btn.tiivis[aria-pressed='true']) {
		color: var(--sun);
		border-color: var(--sun);
	}

	@media (max-width: 40rem) {
		/* Puhelimella neljä pientä painiketta mahtuu yhdelle riville: kuvake ja lyhyt nimi sen alla. */
		.rivi.pienet {
			flex-wrap: nowrap;
			align-items: stretch;
			gap: 0.4rem;
		}
		.rivi.pienet > :global(*) {
			flex: 1 1 0;
			min-width: 0;
		}
		.rivi.pienet :global(.btn.tiivis) {
			width: 100%;
			flex-direction: column;
			gap: 0.25rem;
			padding: 0.5rem 0.2rem;
			font-size: 0.78rem;
			line-height: 1.15;
			text-align: center;
			white-space: normal;
		}
		.rivi.paa > :global(.btn.primary) {
			flex: 1 1 auto;
			justify-content: center;
		}
	}

	.kausi-lataus {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.7rem;
		padding: 0 0 0.8rem;
	}

	.kausi-tila {
		font-size: var(--fs-s);
		opacity: 0.85;
	}

	.kausi-tila.err {
		color: var(--danger, #ff8a7a);
		opacity: 1;
	}

	/* 1.18 / 0.33.0 (M3): jakson painikkeet yhtenä ryhmänä oikeassa yläkulmassa. */
	.ep-napit {
		position: absolute;
		top: 0.4rem;
		right: 0.4rem;
		display: flex;
		align-items: center;
		gap: 0.4rem;
	}

	.raitavalinta {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		font-size: 0.9rem;
		color: var(--muted, inherit);
	}

	.raitavalinta select {
		max-width: 16rem;
	}

	.horizon {
		position: absolute;
		left: var(--gutter);
		right: var(--gutter);
		bottom: 0;
		height: 1px;
		background: linear-gradient(90deg, var(--sun), color-mix(in oklab, var(--sun) 30%, transparent) 55%, transparent);
		box-shadow: 0 0 18px 1px var(--sun-soft);
	}

	/* Jaksot */
	.episodes {
		margin-top: 2.2rem;
	}

	.seasons {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		margin-bottom: 1.4rem;
	}

	.seasons button {
		border: 1px solid var(--line);
		background: transparent;
		border-radius: 999px;
		padding: 0.45rem 1.05rem;
		cursor: pointer;
		color: var(--frost);
		font-weight: 600;
	}

	.seasons button:hover {
		color: var(--snow);
		border-color: var(--frost);
	}

	.seasons button.active {
		color: var(--sun-ink);
		background: var(--sun);
		border-color: var(--sun);
	}

	.eps {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
		max-width: 64rem;
	}

	.ep {
		display: grid;
		grid-template-columns: clamp(9rem, 6rem + 9vw, 15rem) 1fr;
		gap: 1.2rem;
		align-items: start;
		padding: 0.7rem;
		border-radius: 10px;
	}

	.ep:hover {
		background: var(--night-1);
	}

	.still {
		position: relative;
		aspect-ratio: 16 / 9;
		border-radius: var(--radius);
		overflow: hidden;
		background: var(--night-2);
	}

	.still img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.play {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		color: #fff;
		background: rgb(0 0 0 / 0.35);
		opacity: 0;
		transition: opacity 0.15s var(--ease);
	}

	.ep:hover .play,
	.ep:focus-visible .play {
		opacity: 1;
	}

	.bar {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 4px;
		background: rgb(0 0 0 / 0.5);
	}

	.bar::after {
		content: '';
		position: absolute;
		inset: 0;
		right: calc((1 - var(--p)) * 100%);
		background: var(--sun);
	}

	.ep-text {
		display: grid;
		gap: 0.3rem;
		min-width: 0;
	}

	.ep-title {
		display: flex;
		align-items: baseline;
		gap: 0.7rem;
		font-weight: 650;
		font-size: var(--fs-l);
	}

	.num {
		color: var(--sun);
		font-variant-numeric: tabular-nums;
		min-width: 1.4ch;
	}

	.seen {
		color: var(--lichen);
		align-self: center;
	}

	.ep-overview {
		color: var(--frost);
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		max-width: 46rem;
	}

	.ep-meta {
		color: var(--mist);
		font-size: var(--fs-s);
	}

	/* Tiedot */
	.facts {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 22rem), 1fr));
		gap: 2rem 4rem;
		margin-top: 2.6rem;
		max-width: 80rem;
	}

	dl {
		margin: 0;
		display: grid;
		gap: 1rem;
		align-content: start;
	}

	dt {
		color: var(--mist);
		font-size: var(--fs-s);
		font-weight: 600;
		margin-bottom: 0.2rem;
	}

	dd {
		margin: 0;
	}

	.cast ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(12rem, 1fr));
		gap: 0.45rem 1.4rem;
	}

	.cast li {
		display: grid;
	}

	.role {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	/* 1.4.2: lyhennettyjen henkilölistojen napit. */
	.kaikki-nayttelijat {
		margin: 0.5rem 0 0 -0.5rem;
		padding-inline: 0.5rem;
	}

	.lisaa-nimet {
		padding: 0.2rem 0;
		border: 0;
		background: none;
		color: var(--sun);
		font: inherit;
		text-decoration: underline;
		text-decoration-color: color-mix(in srgb, currentColor 35%, transparent);
		text-underline-offset: 0.18em;
		cursor: pointer;
	}

	.lisaa-nimet:hover,
	.lisaa-nimet:focus-visible {
		text-decoration-color: currentColor;
	}

	.track {
		display: block;
	}

	.end {
		height: 4rem;
	}

	@media (max-width: 640px) {
		.ep {
			grid-template-columns: 1fr;
			gap: 0.6rem;
		}
	}

	/* beta.17: Oma lista – täytetty sydän, kun kohde on listalla. */
	.fav[aria-pressed='true'] {
		color: var(--sun);
	}
	.fav[aria-pressed='true'] :global(svg path) {
		fill: currentColor;
	}

	.sub-add {
		margin-left: 0.4rem;
		padding: 0.15rem 0.7rem;
		border: 1px solid var(--line);
		border-radius: 999px;
		background: transparent;
		color: var(--sun);
		font: inherit;
		font-size: 0.9rem;
		cursor: pointer;
	}

	.sub-add:hover,
	.sub-add:focus-visible {
		border-color: var(--sun);
	}

	.dl-msg {
		margin: 0.6rem 0 0;
		font-size: 0.9rem;
		opacity: 0.85;
	}
	.dl-msg.err {
		color: var(--puolukka, #e07a7a);
	}
	.eps li {
		position: relative;
	}
	/* 1.6: puuttuvat jaksot. */
	.puuttuvat {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem 1.2rem;
		max-width: 64rem;
		margin: 0 0 1rem;
		padding: 0.8rem 1rem;
		border-radius: 10px;
		background: var(--night-1);
	}

	.puuttuvat p {
		margin: 0;
	}

	.puuttuvat-otsikko {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		font-weight: 650;
	}

	.puuttuvat-tila,
	.puuttuvat-tulossa {
		color: var(--mist);
	}

	.puuttuvat-tila.virhe {
		color: var(--puolukka, #e07a7a);
		opacity: 1;
	}

	.puuttuvat-tulossa {
		flex-basis: 100%;
	}

	.ep.puuttuva {
		opacity: 0.6;
	}

	.ep.puuttuva:hover {
		background: none;
	}

	.still.tyhja {
		display: grid;
		place-items: center;
		border: 1px dashed currentColor;
		background: none;
	}

	.puuttuva-merkki {
		display: inline-block;
		margin-right: 0.6rem;
		padding: 0.05rem 0.5rem;
		border: 1px solid currentColor;
		border-radius: 999px;
		font-size: 0.85em;
	}

	.puuttuva-merkki.latautuu {
		color: var(--sun);
	}
</style>
