<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get } from '$lib/api';
	import { t } from '$lib/i18n';
	import { music } from '$lib/music.svelte';
	import { session } from '$lib/session.svelte';
	import type { Item, Library } from '$lib/types';
	import AlbumCard from './AlbumCard.svelte';
	import ArtistCard from './ArtistCard.svelte';
	import Icon from './Icon.svelte';

	let { library }: { library: Library } = $props();

	const PAGE = 60;
	const SORTS = ['added', 'name', 'artist', 'year', 'random'] as const;
	type Sort = (typeof SORTS)[number];

	const view = $derived(page.url.searchParams.get('nakyma') === 'esittajat' ? 'artists' : 'albums');
	const sort = $derived<Sort>(SORTS.includes(page.url.searchParams.get('sort') as Sort) ? (page.url.searchParams.get('sort') as Sort) : 'added');
	const genre = $derived(page.url.searchParams.get('genre') ?? '');

	let items = $state<Item[]>([]);
	let total = $state(0);
	let genres = $state<string[]>([]);
	let status = $state<'loading' | 'ready' | 'more' | 'error'>('loading');
	let shuffling = $state(false);
	let sentinel = $state<HTMLDivElement>();
	let generation = 0;

	function query(start: number): string {
		const q = new URLSearchParams({ parentId: library.id, start: String(start), limit: String(PAGE) });
		if (view === 'artists') return `/api/music/artists?${q}`;
		q.set('sort', sort);
		if (genre) q.set('genre', genre);
		return `/api/music/albums?${q}`;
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
		void [library.id, view, sort, genre, session.me?.profile?.id];
		load();
	});

	$effect(() => {
		const libId = library.id;
		get<{ genres: string[] }>(`/api/genres?parentId=${encodeURIComponent(libId)}`)
			.then((r) => {
				if (libId === library.id) genres = r.genres;
			})
			.catch(() => (genres = []));
	});

	$effect(() => {
		if (!sentinel) return;
		const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && more(), { rootMargin: '800px 0px' });
		io.observe(sentinel);
		return () => io.disconnect();
	});

	function setParams(changes: Record<string, string | null>): void {
		const url = new URL(page.url);
		for (const [k, v] of Object.entries(changes)) {
			if (v) url.searchParams.set(k, v);
			else url.searchParams.delete(k);
		}
		goto(url, { replaceState: true, keepFocus: true, noScroll: true });
	}

	async function shuffleAll(): Promise<void> {
		shuffling = true;
		try {
			await music.shuffleLibrary(library.id);
		} catch {
			/* soitin näyttää virheen */
		} finally {
			shuffling = false;
		}
	}
</script>

<div class="page library">
	<header>
		<h1 class="title-font">{library.name}</h1>
		{#if status !== 'loading' && status !== 'error'}
			<p class="count">{view === 'artists' ? t.music.artistCount(total) : t.music.albumCount(total)}</p>
		{/if}
		<button class="btn primary shuffle" type="button" onclick={shuffleAll} disabled={shuffling} data-autofocus>
			<Icon name="shuffle" />{t.music.shuffleAll}
		</button>
	</header>

	<div class="bar">
		<div class="tabs" role="tablist" aria-label={t.music.view}>
			<button
				type="button"
				role="tab"
				aria-selected={view === 'albums'}
				aria-controls="musiikki-sisalto"
				onclick={() => setParams({ nakyma: null })}
			>
				{t.music.albums}
			</button>
			<button
				type="button"
				role="tab"
				aria-selected={view === 'artists'}
				aria-controls="musiikki-sisalto"
				onclick={() => setParams({ nakyma: 'esittajat', sort: null, genre: null })}
			>
				{t.music.artists}
			</button>
		</div>
		{#if view === 'albums'}
			<div class="filters">
				<label class="field">
					<span>{t.library.sort}</span>
					<select class="input" value={sort} onchange={(e) => setParams({ sort: e.currentTarget.value === 'added' ? null : e.currentTarget.value })}>
						{#each SORTS as s (s)}
							<option value={s}>{t.music.sorts[s]}</option>
						{/each}
					</select>
				</label>
				{#if genres.length}
					<label class="field">
						<span>{t.library.genre}</span>
						<select class="input" value={genre} onchange={(e) => setParams({ genre: e.currentTarget.value || null })}>
							<option value="">{t.library.allGenres}</option>
							{#each genres as g (g)}
								<option value={g}>{g}</option>
							{/each}
						</select>
					</label>
				{/if}
			</div>
		{/if}
	</div>

	<div id="musiikki-sisalto" role="tabpanel">
		{#if status === 'error'}
			<p class="notice error" role="alert">{t.app.offline}</p>
			<button class="btn" type="button" onclick={load}>{t.app.retry}</button>
		{:else if status === 'loading'}
			<div class="grid" class:people={view === 'artists'} aria-busy="true">
				{#each Array(12) as _, i (i)}
					<div class="ghost"></div>
				{/each}
			</div>
		{:else if items.length === 0}
			<p class="notice">{view === 'artists' ? t.music.noArtists : genre ? t.library.empty : t.music.noAlbums}</p>
		{:else}
			<div class="grid" class:people={view === 'artists'}>
				{#each items as item (item.id)}
					{#if view === 'artists'}
						<ArtistCard {item} fill />
					{:else}
						<AlbumCard {item} fill width={260} />
					{/if}
				{/each}
			</div>
			{#if items.length < total}
				<div class="more" bind:this={sentinel}>
					<button class="btn" type="button" onclick={more} disabled={status === 'more'}>{t.library.loadMore}</button>
				</div>
			{/if}
		{/if}
	</div>
</div>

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

	.shuffle {
		margin-left: auto;
		align-self: center;
	}

	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		justify-content: space-between;
		gap: 1rem 1.4rem;
		margin-bottom: 2rem;
	}

	.tabs {
		display: inline-flex;
		gap: 0.25rem;
		padding: 0.25rem;
		border-radius: 10px;
		background: var(--night-1);
		border: 1px solid var(--line);
	}

	.tabs button {
		min-height: 2.5rem;
		padding: 0.4rem 1.1rem;
		border: 0;
		border-radius: 7px;
		background: none;
		color: var(--frost);
		font-weight: 600;
		cursor: pointer;
	}

	.tabs button:hover {
		color: var(--snow);
	}

	.tabs button[aria-selected='true'] {
		background: var(--night-3);
		color: var(--snow);
	}

	.filters {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 1rem 1.4rem;
	}

	.filters .field {
		min-width: 12rem;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
	}

	.grid.people {
		grid-template-columns: repeat(auto-fill, minmax(clamp(6.6rem, 5rem + 5vw, 10.5rem), 1fr));
	}

	.ghost {
		aspect-ratio: 1;
		border-radius: var(--radius);
		background: var(--night-1);
	}

	.people .ghost {
		border-radius: 50%;
	}

	.more {
		display: grid;
		place-items: center;
		padding: 2.4rem 0;
	}

	@media (max-width: 720px) {
		.shuffle {
			margin-left: 0;
			width: 100%;
		}
	}
</style>
