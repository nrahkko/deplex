<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get } from '$lib/api';
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { Item } from '$lib/types';
	import MusicLibrary from '$lib/components/MusicLibrary.svelte';
	import Poster from '$lib/components/Poster.svelte';

	const PAGE = 60;
	const SORTS = ['added', 'name', 'year', 'rating', 'random'] as const;
	type Sort = (typeof SORTS)[number];

	const id = $derived(page.params.id ?? '');
	const library = $derived(catalog.library(id));
	const series = $derived(library?.type === 'tvshows');
	// Musiikkikirjastolla on oma näkymänsä (albumit ja esittäjät).
	const musicLib = $derived(library?.type === 'music');
	const sort = $derived<Sort>(SORTS.includes(page.url.searchParams.get('sort') as Sort) ? (page.url.searchParams.get('sort') as Sort) : 'added');
	const genre = $derived(page.url.searchParams.get('genre') ?? '');
	const unplayed = $derived(page.url.searchParams.get('unplayed') === '1');

	let items = $state<Item[]>([]);
	let total = $state(0);
	let genres = $state<string[]>([]);
	let status = $state<'loading' | 'ready' | 'more' | 'error'>('loading');
	let sentinel = $state<HTMLDivElement>();
	let generation = 0;

	function query(start: number): string {
		const q = new URLSearchParams({ parentId: id, sort, start: String(start), limit: String(PAGE) });
		if (library) q.set('type', series ? 'series' : 'movie');
		if (genre) q.set('genre', genre);
		if (unplayed) q.set('unplayed', 'true');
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
		void [id, sort, genre, unplayed, session.me?.profile?.id];
		if (catalog.ready && library && !musicLib) load();
	});

	$effect(() => {
		const libId = id;
		if (!catalog.ready || musicLib) return;
		get<{ genres: string[] }>(`/api/genres?parentId=${encodeURIComponent(libId)}`)
			.then((r) => {
				if (libId === id) genres = r.genres;
			})
			.catch(() => (genres = []));
	});

	$effect(() => {
		if (!sentinel) return;
		const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && more(), { rootMargin: '800px 0px' });
		io.observe(sentinel);
		return () => io.disconnect();
	});

	function setParam(key: string, value: string | null): void {
		const url = new URL(page.url);
		if (value) url.searchParams.set(key, value);
		else url.searchParams.delete(key);
		goto(url, { replaceState: true, keepFocus: true, noScroll: true });
	}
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
		{#if status !== 'loading' && status !== 'error'}
			<p class="count">{t.library.count(total, series)}</p>
		{/if}
	</header>

	<div class="filters">
		<label class="field">
			<span>{t.library.sort}</span>
			<select class="input" value={sort} onchange={(e) => setParam('sort', e.currentTarget.value === 'added' ? null : e.currentTarget.value)}>
				{#each SORTS as s (s)}
					<option value={s}>{t.library.sorts[s]}</option>
				{/each}
			</select>
		</label>
		{#if genres.length}
			<label class="field">
				<span>{t.library.genre}</span>
				<select class="input" value={genre} onchange={(e) => setParam('genre', e.currentTarget.value || null)}>
					<option value="">{t.library.allGenres}</option>
					{#each genres as g (g)}
						<option value={g}>{g}</option>
					{/each}
				</select>
			</label>
		{/if}
		<label class="check">
			<input type="checkbox" checked={unplayed} onchange={(e) => setParam('unplayed', e.currentTarget.checked ? '1' : null)} />
			<span>{t.library.unplayed}</span>
		</label>
	</div>

	{#if catalog.ready && !library}
		<p class="notice">{t.item.notFound}</p>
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
		margin-bottom: 2rem;
	}

	.filters .field {
		min-width: 12rem;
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

	.more {
		display: grid;
		place-items: center;
		padding: 2.4rem 0;
	}
</style>
