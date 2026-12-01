<script lang="ts">
	import { page } from '$app/state';
	import { ApiError, get, sized } from '$lib/api';
	import { blurhashUrl } from '$lib/blurhash';
	import { runtime } from '$lib/format';
	import { t } from '$lib/i18n';
	import { music, shuffled } from '$lib/music.svelte';
	import { session } from '$lib/session.svelte';
	import type { AlbumDetail, Item } from '$lib/types';
	import Icon from '$lib/components/Icon.svelte';
	import TrackList from '$lib/components/TrackList.svelte';

	const id = $derived(page.params.id ?? '');

	let album = $state<AlbumDetail | null>(null);
	let tracks = $state<Item[]>([]);
	let status = $state<'loading' | 'ready' | 'missing' | 'error'>('loading');
	let open = $state(false);
	let loaded = $state(false);

	const cover = $derived(album ? sized(album.images.poster, 640) : undefined);
	const wash = $derived(album ? sized(album.images.poster, 120) : undefined);
	const placeholder = $derived(album ? blurhashUrl(album.images.posterHash) : undefined);
	const artists = $derived(album?.albumArtists?.length ? album.albumArtists : album?.albumArtist ? [{ id: null, name: album.albumArtist }] : []);
	const facts = $derived(
		album
			? [album.year ? String(album.year) : null, album.genres?.length ? album.genres.join(', ') : null].filter((x): x is string => !!x)
			: []
	);
	const length = $derived(album ? [t.music.trackCount(tracks.length), runtime(album.totalTicks)].filter(Boolean).join(', ') : '');
	// Soiko tämä albumi juuri nyt: pääpainike on silloin tauko ja jatka.
	const mine = $derived(!!album && music.active && music.current?.albumId === album.id);

	async function load(albumId: string): Promise<void> {
		status = 'loading';
		loaded = false;
		open = false;
		try {
			const r = await get<{ album: AlbumDetail; tracks: Item[] }>(`/api/music/albums/${albumId}`);
			if (albumId !== id) return;
			album = r.album;
			tracks = r.tracks;
			status = 'ready';
		} catch (e) {
			status = e instanceof ApiError && (e.status === 404 || e.status === 400) ? 'missing' : 'error';
		}
	}

	$effect(() => {
		void session.me?.profile?.id;
		load(id);
	});

	function playMain(): void {
		if (mine) music.toggle();
		else music.play(tracks, 0);
	}
</script>

<svelte:head>
	<title>{album ? `${album.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

{#if status === 'missing'}
	<div class="page top"><p class="notice">{t.music.notFound}</p></div>
{:else if status === 'error'}
	<div class="page top">
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={() => load(id)}>{t.app.retry}</button>
	</div>
{:else if status === 'ready' && album}
	<article class="album">
		{#if wash}
			<div class="wash" aria-hidden="true" style:background-image={`url(${wash})`}></div>
		{/if}
		<header class="page head">
			<div class="cover" style:background-image={placeholder ? `url(${placeholder})` : undefined}>
				{#if cover}
					<img src={cover} alt="" class:loaded onload={() => (loaded = true)} />
				{:else}
					<Icon name="musiikki" size="3rem" />
				{/if}
			</div>
			<div class="info">
				<h1 class="title-font">{album.name}</h1>
				{#if artists.length}
					<p class="artists">
						{#each artists as a, i (a.name)}
							{#if i > 0}<span class="sep">, </span>{/if}
							{#if a.id}<a href={`/esittaja/${a.id}`}>{a.name}</a>{:else}<span>{a.name}</span>{/if}
						{/each}
					</p>
				{/if}
				{#if facts.length}<p class="facts">{facts.join(', ')}</p>{/if}
				<p class="facts">{length}</p>
				<div class="actions">
					<button class="btn primary" type="button" onclick={playMain} disabled={!tracks.length} data-autofocus>
						<Icon name={mine && music.playing ? 'pause' : 'play'} />
						{mine ? (music.playing ? t.music.pause : t.music.resume) : t.music.play}
					</button>
					<button class="btn" type="button" onclick={() => music.play(shuffled(tracks))} disabled={tracks.length < 2}>
						<Icon name="shuffle" />{t.music.shuffle}
					</button>
				</div>
			</div>
		</header>

		<section class="page list" aria-label={t.music.tracks}>
			{#if tracks.length}
				<TrackList {tracks} albumArtist={album.albumArtist} discs={album.discs} onplay={(i) => music.play(tracks, i)} />
			{:else}
				<p class="notice">{t.music.emptyAlbum}</p>
			{/if}
		</section>

		{#if album.overview}
			<section class="page about">
				<h2>{t.music.about}</h2>
				<p class="overview" class:open>{album.overview}</p>
				{#if album.overview.length > 320}
					<button class="btn quiet" type="button" onclick={() => (open = !open)} aria-expanded={open}>{open ? t.music.less : t.music.more}</button>
				{/if}
			</section>
		{/if}
	</article>
{:else}
	<div class="page top" aria-busy="true">
		<div class="ghost"></div>
	</div>
{/if}

<style>
	.top {
		padding-top: 6.4rem;
		display: grid;
		gap: 1rem;
		justify-items: start;
	}

	.ghost {
		width: min(20rem, 70vw);
		aspect-ratio: 1;
		border-radius: var(--radius);
		background: var(--night-1);
	}

	.album {
		position: relative;
		isolation: isolate;
		padding-bottom: 3rem;
		/* Suurennettu väripinta ei saa leventää sivua (puhelimessa näkymä loitontuisi). */
		overflow: hidden;
		overflow: clip;
	}

	/* Kannen värit valuvat sivun yläosaan; käyttöliittymä pysyy hiljaisena. */
	.wash {
		position: absolute;
		inset: 0 0 auto;
		height: 34rem;
		z-index: -1;
		background-size: cover;
		background-position: center;
		filter: blur(64px) saturate(1.15);
		opacity: 0.38;
		transform: scale(1.2);
		mask-image: linear-gradient(180deg, #000 30%, transparent);
	}

	:global([data-savy='vaalea']) .wash {
		opacity: 0.22;
	}

	.head {
		display: grid;
		grid-template-columns: minmax(10rem, 19rem) minmax(0, 1fr);
		align-items: end;
		gap: clamp(1.4rem, 3vw, 3rem);
		padding-top: 6.4rem;
		padding-bottom: 2.4rem;
	}

	.cover {
		display: grid;
		place-items: center;
		aspect-ratio: 1;
		border-radius: 8px;
		overflow: hidden;
		background-color: var(--night-2);
		background-size: cover;
		box-shadow: 0 28px 60px -28px rgb(0 0 0 / 0.75);
		color: var(--frost);
	}

	.cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0;
		transition: opacity 0.3s var(--ease);
	}

	.cover img.loaded {
		opacity: 1;
	}

	.info {
		display: grid;
		gap: 0.35rem;
		min-width: 0;
	}

	h1 {
		font-size: var(--fs-3xl);
		line-height: 1.05;
		overflow-wrap: anywhere;
		margin-bottom: 0.35rem;
	}

	.artists {
		font-size: var(--fs-l);
		font-weight: 600;
	}

	.artists a {
		border-radius: 4px;
	}

	.artists a:hover {
		color: var(--sun);
	}

	.facts {
		color: var(--frost);
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
		margin-top: 1.2rem;
	}

	.list {
		max-width: 64rem;
	}

	.about {
		max-width: 46rem;
		margin-top: 2.4rem;
		display: grid;
		gap: 0.6rem;
		justify-items: start;
	}

	.about h2 {
		font-size: var(--fs-l);
	}

	.overview {
		font-family: var(--font-title);
		font-size: var(--fs-l);
		line-height: 1.6;
		color: var(--frost);
		display: -webkit-box;
		-webkit-line-clamp: 5;
		line-clamp: 5;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.overview.open {
		display: block;
	}

	@media (max-width: 720px) {
		.head {
			grid-template-columns: 1fr;
			justify-items: start;
		}

		.cover {
			width: min(16rem, 72vw);
		}
	}
</style>
