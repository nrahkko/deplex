<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get } from '$lib/api';
	import { t } from '$lib/i18n';
	import { henkiloKuvaUrl, kuvaUrl } from '$lib/kuvat';
	import { session } from '$lib/session.svelte';
	import type { Kuva, KuvaAlbumi, KuvaHenkilo, KuvaMuisto, KuvatTila } from '$lib/types';
	import Icon from '$lib/components/Icon.svelte';
	import KuvaKatselin from '$lib/components/KuvaKatselin.svelte';
	import KuvaRuudukko from '$lib/components/KuvaRuudukko.svelte';

	// 1.10 (päätös 6.12.2026: B): Kuvat-osio. Pääprofiili: muistot, aikajana, albumit (omat ja jaetut) ja henkilöt.
	// Muut profiilit: vain pääprofiilin sallimat albumit (aikajana = niiden kuvat yhdessä).
	const TABS = ['aikajana', 'albumit', 'henkilot'] as const;
	type Tab = (typeof TABS)[number];

	const params = $derived(page.url.searchParams);
	const albumiId = $derived(params.get('albumi'));
	const henkiloId = $derived(params.get('henkilo'));
	const tab = $derived<Tab>(TABS.includes(params.get('nakyma') as Tab) ? (params.get('nakyma') as Tab) : 'aikajana');
	const profileId = $derived(session.me?.profile?.id ?? '');

	let tila = $state<KuvatTila | null>(null);
	let muistot = $state<KuvaMuisto[]>([]);
	let albumit = $state<KuvaAlbumi[] | null>(null);
	let henkilot = $state<KuvaHenkilo[] | null>(null);
	let virhe = $state(false);
	let muisto = $state<{ kuvat: Kuva[]; index: number } | null>(null);
	let ladattuProfiilille = '';

	const omistaja = $derived(tila?.omistaja ?? false);
	const tabit = $derived(TABS.filter((x) => x !== 'henkilot' || omistaja));
	const immichUrl = $derived(omistaja ? (tila?.immichUrl ?? null) : null);
	const albumi = $derived(albumiId ? (albumit ?? []).find((a) => a.id === albumiId) ?? null : null);
	const henkilo = $derived(henkiloId ? (henkilot ?? []).find((h) => h.id === henkiloId) ?? null : null);

	async function lataa(): Promise<void> {
		virhe = false;
		try {
			tila = await get<KuvatTila>('/api/kuvat');
			if (!tila.nakyy) return;
			albumit = null;
			henkilot = null;
			muistot = [];
			get<{ muistot: KuvaMuisto[] }>('/api/kuvat/muistot')
				.then((r) => (muistot = r.muistot))
				.catch(() => (muistot = []));
			get<{ albumit: KuvaAlbumi[] }>('/api/kuvat/albumit')
				.then((r) => (albumit = r.albumit))
				.catch(() => (albumit = []));
			if (tila.omistaja) {
				get<{ henkilot: KuvaHenkilo[] }>('/api/kuvat/henkilot')
					.then((r) => (henkilot = r.henkilot))
					.catch(() => (henkilot = []));
			}
		} catch {
			virhe = true;
		}
	}

	$effect(() => {
		if (!profileId || ladattuProfiilille === profileId) return;
		ladattuProfiilille = profileId;
		lataa();
	});

	function valitse(next: Tab): void {
		const url = new URL(page.url);
		url.search = '';
		if (next !== 'aikajana') url.searchParams.set('nakyma', next);
		goto(url, { keepFocus: true, noScroll: true });
	}

	function vuotta(n: number): string {
		return t.kuvat.vuottaSitten(n);
	}
</script>

<svelte:head><title>{t.kuvat.title} · {session.appName}</title></svelte:head>

<div class="page kuvat" data-kuvat={albumiId ? 'albumi' : henkiloId ? 'henkilo' : tab}>
	{#if virhe}
		<header class="top"><h1>{t.kuvat.title}</h1></header>
		<p class="notice error" role="alert">{t.kuvat.virhe}</p>
		<button class="btn" type="button" onclick={lataa}>{t.app.retry}</button>
	{:else if tila && !tila.nakyy}
		<header class="top"><h1>{t.kuvat.title}</h1></header>
		<p class="notice" data-kuvat-ei>{tila.kaytossa ? (tila.avain ? t.kuvat.eiAlbumeja : t.kuvat.asetukset.eiKaytossa) : t.kuvat.eiPalvelua}</p>
	{:else if !tila}
		<p class="muted">{t.app.loading}</p>
	{:else if albumiId}
		<header class="top">
			<a class="takaisin" href="/kuvat?nakyma=albumit"><Icon name="chevronLeft" />{t.kuvat.albumit}</a>
			<h1>{albumi?.nimi ?? t.kuvat.albumit}</h1>
			{#if albumi}<p class="intro">{t.kuvat.kuvia(albumi.maara)}{#if albumi.jaettu} · {t.kuvat.jaettu}{/if}</p>{/if}
		</header>
		<KuvaRuudukko albumi={albumiId} {immichUrl} />
	{:else if henkiloId}
		<header class="top">
			<a class="takaisin" href="/kuvat?nakyma=henkilot"><Icon name="chevronLeft" />{t.kuvat.henkilot}</a>
			<h1>{henkilo?.nimi ?? t.kuvat.henkilot}</h1>
		</header>
		<KuvaRuudukko henkilo={henkiloId} {immichUrl} />
	{:else}
		<header class="top">
			<h1>{t.kuvat.title}</h1>
			{#if immichUrl}
				<a class="intro" href={immichUrl} target="_blank" rel="noopener noreferrer">{t.kuvat.avaaImmich}</a>
			{/if}
		</header>

		{#if muistot.length}
			<section class="muistot" aria-labelledby="muistot" data-muistot>
				<h2 id="muistot">{t.kuvat.muistot}</h2>
				<div class="muistorivi">
					{#each muistot as m (m.id)}
						<button type="button" class="muisto" onclick={() => (muisto = { kuvat: m.kuvat, index: 0 })} data-muisto={m.vuosi}>
							<img src={kuvaUrl(m.kuvat[0].id)} alt="" loading="lazy" />
							<span class="nimi">{vuotta(m.vuottaSitten)}</span>
						</button>
					{/each}
				</div>
			</section>
		{/if}

		<div class="tabs" role="tablist" aria-label={t.kuvat.title}>
			{#each tabit as id (id)}
				<button type="button" role="tab" class="tab" aria-selected={tab === id} class:active={tab === id} onclick={() => valitse(id)} data-kuvat-tab={id}>
					{t.kuvat.tabs[id]}
				</button>
			{/each}
		</div>

		<div class="panel" role="tabpanel">
			{#if tab === 'aikajana'}
				<KuvaRuudukko {immichUrl} />
			{:else if tab === 'albumit'}
				{#if albumit === null}
					<p class="muted">{t.app.loading}</p>
				{:else if !albumit.length}
					<p class="muted">{t.kuvat.albumitTyhja}</p>
				{:else}
					<div class="albumit">
						{#each albumit as a (a.id)}
							<a class="albumi" href={`/kuvat?albumi=${a.id}`} data-albumi={a.id}>
								<span class="kansi">
									{#if a.kansi}<img src={kuvaUrl(a.kansi)} alt="" loading="lazy" />{:else}<Icon name="kuvat" size="2em" />{/if}
								</span>
								<span class="animi">{a.nimi}</span>
								<span class="muted small">{t.kuvat.kuvia(a.maara)}{#if a.jaettu} · {t.kuvat.jaettu}{/if}</span>
							</a>
						{/each}
					</div>
				{/if}
			{:else if henkilot === null}
				<p class="muted">{t.app.loading}</p>
			{:else if !henkilot.length}
				<p class="muted">{t.kuvat.henkilotTyhja}</p>
			{:else}
				<div class="henkilot">
					{#each henkilot as h (h.id)}
						<a class="henkilo" href={`/kuvat?henkilo=${h.id}`} data-henkilo={h.id}>
							<img src={henkiloKuvaUrl(h.id)} alt="" loading="lazy" />
							<span>{h.nimi}</span>
						</a>
					{/each}
				</div>
			{/if}
		</div>
	{/if}
</div>

{#if muisto}
	<KuvaKatselin kuvat={muisto.kuvat} bind:index={muisto.index} onclose={() => (muisto = null)} {immichUrl} />
{/if}

<style>
	.kuvat {
		padding-top: 6.4rem;
		display: grid;
		/* 1.10.1: sarake ei saa venyä sisällön mukaan. Muistorivi vierii vaakaan, ja ilman tätä sen koko leveys
		   levitti sivun puhelimella yli näytön, jolloin selain loitonsi koko sivun (myös yläpalkin). */
		grid-template-columns: minmax(0, 1fr);
		align-content: start;
		gap: 1.2rem;
	}

	.kuvat > :global(*) {
		min-width: 0;
	}

	.top {
		display: grid;
		gap: 0.3rem;
	}

	.intro {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.takaisin {
		display: inline-flex;
		align-items: center;
		gap: 0.2rem;
		color: var(--frost);
		font-size: var(--fs-s);
		text-decoration: none;
	}

	.muistot h2 {
		font-size: var(--fs-l);
		margin: 0 0 0.6rem;
	}

	.muistorivi {
		display: flex;
		gap: 0.8rem;
		overflow-x: auto;
		padding-bottom: 0.4rem;
	}

	.muisto {
		position: relative;
		flex: none;
		width: 11rem;
		aspect-ratio: 3 / 4;
		border: 0;
		padding: 0;
		border-radius: var(--radius, 12px);
		overflow: hidden;
		cursor: pointer;
		background: var(--night-2, #1b2230);
	}

	.muisto img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.muisto .nimi {
		position: absolute;
		inset: auto 0 0 0;
		padding: 1.6rem 0.7rem 0.6rem;
		background: linear-gradient(transparent, rgb(0 0 0 / 0.75));
		color: #fff;
		font-weight: 600;
		text-align: left;
	}

	.tabs {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		border-bottom: 1px solid var(--line);
		padding-bottom: 0.6rem;
	}

	.tab {
		display: inline-flex;
		align-items: center;
		min-height: 2.6rem;
		padding: 0 1rem;
		border-radius: 999px;
		border: 1px solid var(--line);
		background: transparent;
		color: inherit;
		font-size: var(--fs-m);
		cursor: pointer;
	}

	.tab.active {
		background: var(--sun);
		border-color: var(--sun);
		color: var(--night-0, #000);
		font-weight: 600;
	}

	.tab:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 2px;
	}

	.albumit {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(12rem, 1fr));
		gap: 1rem;
	}

	.albumi {
		display: grid;
		gap: 0.25rem;
		color: inherit;
		text-decoration: none;
	}

	.kansi {
		aspect-ratio: 1;
		border-radius: var(--radius, 12px);
		overflow: hidden;
		background: var(--night-2, #1b2230);
		display: grid;
		place-items: center;
	}

	.kansi img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.animi {
		font-weight: 600;
	}

	.henkilot {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(8rem, 1fr));
		gap: 1rem;
	}

	.henkilo {
		display: grid;
		justify-items: center;
		gap: 0.4rem;
		color: inherit;
		text-decoration: none;
		text-align: center;
	}

	.henkilo img {
		width: 7rem;
		height: 7rem;
		border-radius: 50%;
		object-fit: cover;
		background: var(--night-2, #1b2230);
	}

	.small {
		font-size: var(--fs-xs);
	}
</style>
