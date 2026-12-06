<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get, sized } from '$lib/api';
	import { catalog } from '$lib/catalog.svelte';
	import { language } from '$lib/format';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { CollectionCard, FilterOptions, Item } from '$lib/types';
	import Icon from '$lib/components/Icon.svelte';
	import MusicLibrary from '$lib/components/MusicLibrary.svelte';
	import Poster from '$lib/components/Poster.svelte';

	const PAGE = 60;
	const SORTS = ['added', 'name', 'year', 'rating', 'random'] as const;
	type Sort = (typeof SORTS)[number];
	/** 1.2: kielisuodattimien kielet (ISO 639-2). */
	const KIELET = ['fin', 'swe', 'sme', 'eng', 'nor', 'dan', 'deu', 'fra', 'spa', 'ita', 'jpn'] as const;
	/** 1.2: suodattimien URL-parametrit (genre on erikseen, koska niitä voi olla useita). */
	const SUODATTIMET = ['vuosikymmen', 'vuosi', 'ikaraja', 'laatu', 'tekstitys', 'aani', 'studio'] as const;

	const id = $derived(page.params.id ?? '');
	const library = $derived(catalog.library(id));
	const series = $derived(library?.type === 'tvshows');
	// Musiikkikirjastolla on oma näkymänsä (albumit ja esittäjät).
	const musicLib = $derived(library?.type === 'music');
	// 1.9: Radiopajan kirjasto avautuu Radiopaja-sivulle (kappaleet, live-radio, podcastit).
	$effect(() => {
		if (library?.radio) goto('/radiopaja', { replaceState: true });
	});
	const params = $derived(page.url.searchParams);
	const sort = $derived<Sort>(SORTS.includes(params.get('sort') as Sort) ? (params.get('sort') as Sort) : 'added');
	const genres = $derived((params.get('genre') ?? '').split('|').filter(Boolean));
	const unplayed = $derived(params.get('unplayed') === '1');
	const suodatin = $derived(Object.fromEntries(SUODATTIMET.map((k) => [k, params.get(k) ?? ''])) as Record<(typeof SUODATTIMET)[number], string>);
	const kokoelmaNakyma = $derived(!series && params.get('nakyma') === 'kokoelmat');
	const aktiivisia = $derived(genres.length + SUODATTIMET.filter((k) => k !== 'vuosi' && suodatin[k]).length + (suodatin.vuosi && !suodatin.vuosikymmen ? 1 : 0));

	let items = $state<Item[]>([]);
	let total = $state(0);
	let options = $state<FilterOptions | null>(null);
	let status = $state<'loading' | 'ready' | 'more' | 'error'>('loading');
	let sentinel = $state<HTMLDivElement>();
	let paneeli = $state(false);
	let kokoelmat = $state<CollectionCard[] | null>(null);
	let generation = 0;

	const vuodet = $derived(suodatin.vuosikymmen ? (options?.years ?? []).filter((y) => y - (y % 10) === Number(suodatin.vuosikymmen)) : []);

	function query(start: number): string {
		const q = new URLSearchParams({ parentId: id, sort, start: String(start), limit: String(PAGE) });
		if (library) q.set('type', series ? 'series' : 'movie');
		if (genres.length) q.set('genre', genres.join('|'));
		if (unplayed) q.set('unplayed', 'true');
		for (const k of SUODATTIMET) {
			if (!suodatin[k]) continue;
			if (series && (k === 'tekstitys' || k === 'aani')) continue;
			q.set(k, suodatin[k]);
		}
		return `/api/items?${q}`;
	}

	async function load(): Promise<void> {
		const gen = ++generation;
		status = 'loading';
		try {
			const r = await get<{ items: Item[]; total: number }>(query(0));
			if (gen !== generation) return;
			items = r.items;
			total = r.total;
			status = 'ready';
		} catch {
			if (gen === generation) status = 'error';
		}
	}

	async function more(): Promise<void> {
		if (status !== 'ready' || items.length >= total) return;
		const gen = generation;
		status = 'more';
		try {
			const r = await get<{ items: Item[]; total: number }>(query(items.length));
			if (gen !== generation) return;
			const seen = new Set(items.map((i) => i.id));
			items = [...items, ...r.items.filter((i) => !seen.has(i.id))];
			total = r.total;
			status = 'ready';
		} catch {
			if (gen === generation) status = 'ready';
		}
	}

	$effect(() => {
		// Riippuvuudet: kirjasto, rajaukset ja profiili. Odotetaan kirjastolistaa,
		// jotta tiedetään haetaanko elokuvia vai sarjoja.
		void [id, sort, genres.join('|'), unplayed, JSON.stringify(suodatin), kokoelmaNakyma, session.me?.profile?.id];
		if (catalog.ready && library && !musicLib && !kokoelmaNakyma) load();
	});

	$effect(() => {
		const libId = id;
		void session.me?.profile?.id;
		if (!catalog.ready || musicLib || !library) return;
		options = null;
		get<FilterOptions>(`/api/suodattimet?parentId=${encodeURIComponent(libId)}&type=${series ? 'series' : 'movie'}`)
			.then((r) => {
				if (libId === id) options = r;
			})
			.catch(() => (options = null));
	});

	$effect(() => {
		void session.me?.profile?.id;
		if (!kokoelmaNakyma) return;
		kokoelmat = null;
		get<{ kokoelmat: CollectionCard[] }>('/api/kokoelmat')
			.then((r) => (kokoelmat = r.kokoelmat))
			.catch(() => (kokoelmat = []));
	});

	$effect(() => {
		if (!sentinel) return;
		const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && more(), { rootMargin: '800px 0px' });
		io.observe(sentinel);
		return () => io.disconnect();
	});

	function setParams(muutokset: Record<string, string | null>): void {
		const url = new URL(page.url);
		for (const [key, value] of Object.entries(muutokset)) {
			if (value) url.searchParams.set(key, value);
			else url.searchParams.delete(key);
		}
		goto(url, { replaceState: true, keepFocus: true, noScroll: true });
	}
	const setParam = (key: string, value: string | null): void => setParams({ [key]: value });

	function toggleGenre(g: string): void {
		const next = genres.includes(g) ? genres.filter((x) => x !== g) : [...genres, g];
		setParam('genre', next.length ? next.join('|') : null);
	}

	function tyhjenna(): void {
		setParams({ genre: null, ...Object.fromEntries(SUODATTIMET.map((k) => [k, null])) });
	}

	const kieliNimi = (k: string): string => language(k) ?? k;
	const studioNimi = (s: string): string => options?.studios.find((x) => x.id === s)?.name ?? s;

	/** Aktiiviset suodattimet poistettavina siruina. */
	const sirut = $derived.by(() => {
		const out: { avain: string; teksti: string; poista: () => void }[] = [];
		for (const g of genres) out.push({ avain: `g:${g}`, teksti: g, poista: () => toggleGenre(g) });
		if (suodatin.vuosi) out.push({ avain: 'vuosi', teksti: suodatin.vuosi, poista: () => setParam('vuosi', null) });
		else if (suodatin.vuosikymmen) out.push({ avain: 'vk', teksti: t.suodatin.vuosikymmenNimi(Number(suodatin.vuosikymmen)), poista: () => setParams({ vuosikymmen: null, vuosi: null }) });
		if (suodatin.ikaraja) out.push({ avain: 'ika', teksti: t.suodatin.ikarajaNimi(suodatin.ikaraja), poista: () => setParam('ikaraja', null) });
		if (suodatin.laatu) out.push({ avain: 'laatu', teksti: suodatin.laatu === '4k' ? t.suodatin.uhd : t.suodatin.hd, poista: () => setParam('laatu', null) });
		if (suodatin.tekstitys && !series) out.push({ avain: 'teksti', teksti: `${t.suodatin.tekstitys}: ${kieliNimi(suodatin.tekstitys)}`, poista: () => setParam('tekstitys', null) });
		if (suodatin.aani && !series) out.push({ avain: 'aani', teksti: `${t.suodatin.aani}: ${kieliNimi(suodatin.aani)}`, poista: () => setParam('aani', null) });
		if (suodatin.studio) out.push({ avain: 'studio', teksti: studioNimi(suodatin.studio), poista: () => setParam('studio', null) });
		return out;
	});
</script>

<svelte:head>
	<title>{library ? `${library.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

{#if library && musicLib}
	<MusicLibrary {library} />
{:else}
<div class="page library">
	<header>
		<h1 class="title-font">{library?.name ?? ''}</h1>
		{#if !kokoelmaNakyma && status !== 'loading' && status !== 'error'}
			<p class="count">{t.library.count(total, series)}</p>
		{/if}
	</header>

	<div class="filters">
		{#if library && !series}
			<div class="nakyma" role="group" aria-label={t.suodatin.nakyma}>
				<button type="button" class:on={!kokoelmaNakyma} aria-pressed={!kokoelmaNakyma} onclick={() => setParam('nakyma', null)}>{t.suodatin.elokuvat}</button>
				<button type="button" class:on={kokoelmaNakyma} aria-pressed={kokoelmaNakyma} onclick={() => setParam('nakyma', 'kokoelmat')} data-nakyma-kokoelmat>{t.suodatin.kokoelmat}</button>
			</div>
		{/if}
		{#if !kokoelmaNakyma}
			<label class="field">
				<span>{t.library.sort}</span>
				<select class="input" value={sort} onchange={(e) => setParam('sort', e.currentTarget.value === 'added' ? null : e.currentTarget.value)}>
					{#each SORTS as s (s)}
						<option value={s}>{t.library.sorts[s]}</option>
					{/each}
				</select>
			</label>
			<button class="btn" class:on={aktiivisia > 0} type="button" onclick={() => (paneeli = !paneeli)} aria-expanded={paneeli} aria-controls="suodatinpaneeli" data-suodattimet-avaa>
				<Icon name="filter" />{aktiivisia ? t.suodatin.maara(aktiivisia) : t.suodatin.avaa}
			</button>
			<label class="check">
				<input type="checkbox" checked={unplayed} onchange={(e) => setParam('unplayed', e.currentTarget.checked ? '1' : null)} />
				<span>{t.library.unplayed}</span>
			</label>
		{/if}
	</div>

	{#if !kokoelmaNakyma && paneeli}
		<section id="suodatinpaneeli" class="paneeli" aria-label={t.suodatin.avaa} data-suodatinpaneeli>
			{#if options?.genres.length}
				<fieldset class="lajit">
					<legend>{t.suodatin.lajityypit}</legend>
					<p class="muted small">{t.suodatin.lajityypitOhje}</p>
					<div class="chips">
						{#each options.genres as g (g)}
							<label class="chip" class:on={genres.includes(g)}>
								<input type="checkbox" checked={genres.includes(g)} onchange={() => toggleGenre(g)} data-suodatin-genre={g} />
								<span>{g}</span>
							</label>
						{/each}
					</div>
				</fieldset>
			{/if}
			<div class="kentat">
				<label class="field">
					<span>{t.suodatin.vuosikymmen}</span>
					<select class="input" value={suodatin.vuosikymmen} onchange={(e) => setParams({ vuosikymmen: e.currentTarget.value || null, vuosi: null })} data-suodatin="vuosikymmen">
						<option value="">{t.suodatin.kaikki}</option>
						{#each options?.decades ?? [] as d (d)}
							<option value={String(d)}>{t.suodatin.vuosikymmenNimi(d)}</option>
						{/each}
					</select>
				</label>
				{#if suodatin.vuosikymmen && vuodet.length > 1}
					<label class="field">
						<span>{t.suodatin.vuosi}</span>
						<select class="input" value={suodatin.vuosi} onchange={(e) => setParam('vuosi', e.currentTarget.value || null)} data-suodatin="vuosi">
							<option value="">{t.suodatin.kaikki}</option>
							{#each vuodet as y (y)}
								<option value={String(y)}>{y}</option>
							{/each}
						</select>
					</label>
				{/if}
				<label class="field">
					<span>{t.suodatin.ikaraja}</span>
					<select class="input" value={suodatin.ikaraja} onchange={(e) => setParam('ikaraja', e.currentTarget.value || null)} data-suodatin="ikaraja">
						<option value="">{t.suodatin.kaikki}</option>
						{#each options?.ratings ?? [] as r (r)}
							<option value={r}>{t.suodatin.ikarajaNimi(r)}</option>
						{/each}
					</select>
				</label>
				<label class="field">
					<span>{t.suodatin.laatu}</span>
					<select class="input" value={suodatin.laatu} onchange={(e) => setParam('laatu', e.currentTarget.value || null)} data-suodatin="laatu">
						<option value="">{t.suodatin.kaikki}</option>
						<option value="hd">{t.suodatin.hd}</option>
						<option value="4k">{t.suodatin.uhd}</option>
					</select>
				</label>
				{#if !series}
					<label class="field">
						<span>{t.suodatin.tekstitys}</span>
						<select class="input" value={suodatin.tekstitys} onchange={(e) => setParam('tekstitys', e.currentTarget.value || null)} data-suodatin="tekstitys">
							<option value="">{t.suodatin.kaikki}</option>
							{#each KIELET as k (k)}
								<option value={k}>{kieliNimi(k)}</option>
							{/each}
						</select>
					</label>
					<label class="field">
						<span>{t.suodatin.aani}</span>
						<select class="input" value={suodatin.aani} onchange={(e) => setParam('aani', e.currentTarget.value || null)} data-suodatin="aani">
							<option value="">{t.suodatin.kaikki}</option>
							{#each KIELET as k (k)}
								<option value={k}>{kieliNimi(k)}</option>
							{/each}
						</select>
					</label>
				{/if}
				{#if options?.studios.length}
					<label class="field">
						<span>{series ? t.suodatin.kanava : t.suodatin.studio}</span>
						<select class="input" value={suodatin.studio} onchange={(e) => setParam('studio', e.currentTarget.value || null)} data-suodatin="studio">
							<option value="">{t.suodatin.kaikki}</option>
							{#each options.studios as s (s.id)}
								<option value={s.id}>{s.name}</option>
							{/each}
						</select>
					</label>
				{/if}
			</div>
			{#if !series}<p class="muted small">{t.suodatin.kieliOhje}</p>{/if}
			<div class="napit">
				<button class="btn primary" type="button" onclick={() => (paneeli = false)}>{t.suodatin.valmis}</button>
				{#if aktiivisia}<button class="btn" type="button" onclick={tyhjenna} data-suodattimet-tyhjenna>{t.suodatin.tyhjenna}</button>{/if}
			</div>
		</section>
	{/if}

	{#if !kokoelmaNakyma && sirut.length}
		<ul class="sirut" aria-label={t.suodatin.avaa}>
			{#each sirut as s (s.avain)}
				<li><button type="button" onclick={s.poista} data-suodatin-siru={s.avain}>{s.teksti}<Icon name="close" size="0.9em" /></button></li>
			{/each}
		</ul>
	{/if}

	{#if catalog.ready && !library}
		<p class="notice">{t.item.notFound}</p>
	{:else if kokoelmaNakyma}
		{#if kokoelmat === null}
			<div class="grid" aria-busy="true">
				{#each Array(8) as _, i (i)}
					<div class="ghost"></div>
				{/each}
			</div>
		{:else if kokoelmat.length === 0}
			<p class="notice" data-kokoelmat-tyhja>{t.kokoelma.eiKokoelmia}</p>
		{:else}
			<div class="grid" data-kokoelmat>
				{#each kokoelmat as k (k.id)}
					<a class="kokoelma" href={`/kokoelma/${k.id}`} data-kokoelma-kortti={k.id}>
						<span class="kansi">
							{#if k.poster}<img src={sized(k.poster, 300)} alt="" loading="lazy" decoding="async" />{:else}<Icon name="grid" />{/if}
						</span>
						<span class="nimi">{k.name}</span>
						<span class="muted small">{t.kokoelma.maara(k.count)}{#if k.years}{' · '}{k.years}{/if}</span>
					</a>
				{/each}
			</div>
		{/if}
	{:else if status === 'error'}
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={load}>{t.app.retry}</button>
	{:else if status === 'loading'}
		<div class="grid" aria-busy="true">
			{#each Array(12) as _, i (i)}
				<div class="ghost"></div>
			{/each}
		</div>
	{:else if items.length === 0}
		<p class="notice">{t.library.empty}</p>
	{:else}
		<div class="grid">
			{#each items as item (item.id)}
				<Poster {item} fill width={260} />
			{/each}
		</div>
		{#if items.length < total}
			<div class="more" bind:this={sentinel}>
				<button class="btn" type="button" onclick={more} disabled={status === 'more'}>{t.library.loadMore}</button>
			</div>
		{/if}
	{/if}
</div>
{/if}

<style>
	.library {
		padding-top: 6.4rem;
	}

	header {
		display: flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 0.4rem 1.2rem;
		margin-bottom: 1.4rem;
	}

	h1 {
		font-size: var(--fs-2xl);
	}

	.count {
		color: var(--frost);
	}

	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 1rem 1.4rem;
		margin-bottom: 1.2rem;
	}

	.filters .field {
		min-width: 12rem;
	}

	.filters .btn.on {
		border-color: var(--sun);
		color: var(--sun);
	}

	.nakyma {
		display: inline-flex;
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.2rem;
	}

	.nakyma button {
		padding: 0.5rem 1rem;
		border: 0;
		border-radius: 999px;
		background: none;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}

	.nakyma button.on {
		background: var(--night-2, rgb(255 255 255 / 0.08));
		color: var(--sun);
	}

	.check {
		display: inline-flex;
		align-items: center;
		gap: 0.6rem;
		min-height: 2.9rem;
		cursor: pointer;
	}

	.check input {
		width: 1.25rem;
		height: 1.25rem;
		accent-color: var(--sun);
	}

	.paneeli {
		display: grid;
		gap: 1rem;
		margin-bottom: 1.4rem;
		padding: 1rem 1.2rem 1.2rem;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
	}

	.lajit {
		margin: 0;
		padding: 0;
		border: 0;
	}

	.lajit legend {
		padding: 0;
		font-weight: 600;
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		margin-top: 0.5rem;
	}

	.chip {
		display: inline-flex;
		align-items: center;
		padding: 0.35rem 0.8rem;
		border: 1px solid var(--line);
		border-radius: 999px;
		cursor: pointer;
	}

	.chip input {
		position: absolute;
		opacity: 0;
		pointer-events: none;
	}

	.chip.on {
		border-color: var(--sun);
		color: var(--sun);
	}

	.chip:focus-within {
		outline: 2px solid var(--sun);
		outline-offset: 2px;
	}

	.kentat {
		display: flex;
		flex-wrap: wrap;
		gap: 1rem 1.4rem;
	}

	.kentat .field {
		min-width: 11rem;
	}

	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.small {
		font-size: 0.85rem;
	}

	.sirut {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		margin: 0 0 1.6rem;
		padding: 0;
		list-style: none;
	}

	.sirut button {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0.3rem 0.75rem;
		border: 1px solid var(--sun);
		border-radius: 999px;
		background: none;
		color: var(--sun);
		font: inherit;
		font-size: 0.9rem;
		cursor: pointer;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
	}

	.ghost {
		aspect-ratio: 2 / 3;
		border-radius: var(--radius);
		background: var(--night-1);
	}

	.kokoelma {
		display: grid;
		align-content: start;
		gap: 0.35rem;
		min-width: 0;
		color: inherit;
		text-decoration: none;
	}

	.kansi {
		display: grid;
		place-items: center;
		aspect-ratio: 2 / 3;
		border-radius: var(--radius);
		overflow: hidden;
		background: linear-gradient(160deg, var(--night-3), var(--night-1));
		box-shadow: var(--shadow);
		transition: transform 0.18s var(--ease);
	}

	.kokoelma:hover .kansi,
	.kokoelma:focus-visible .kansi {
		transform: translateY(-3px);
	}

	.kansi img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.kokoelma .nimi {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.more {
		display: grid;
		place-items: center;
		padding: 2.4rem 0;
	}
</style>
