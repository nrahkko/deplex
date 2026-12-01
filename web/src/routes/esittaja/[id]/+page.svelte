<script lang="ts">
	import { page } from '$app/state';
	import { ApiError, get, sized } from '$lib/api';
	import { t } from '$lib/i18n';
	import { music } from '$lib/music.svelte';
	import { session } from '$lib/session.svelte';
	import type { Item } from '$lib/types';
	import AlbumCard from '$lib/components/AlbumCard.svelte';
	import Icon from '$lib/components/Icon.svelte';

	const id = $derived(page.params.id ?? '');

	let artist = $state<Item | null>(null);
	let albums = $state<Item[]>([]);
	let status = $state<'loading' | 'ready' | 'missing' | 'error'>('loading');
	let open = $state(false);
	let busy = $state(false);

	const backdrop = $derived(artist ? sized(artist.images.backdrop, 1920) : undefined);
	const portrait = $derived(artist ? sized(artist.images.poster, 320) : undefined);
	const initials = $derived(
		(artist?.name ?? '')
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0]?.toLocaleUpperCase('fi'))
			.join('')
	);

	async function load(artistId: string): Promise<void> {
		status = 'loading';
		open = false;
		try {
			const r = await get<{ artist: Item; albums: Item[] }>(`/api/music/artists/${artistId}`);
			if (artistId !== id) return;
			artist = r.artist;
			albums = r.albums;
			status = 'ready';
		} catch (e) {
			status = e instanceof ApiError && (e.status === 404 || e.status === 400) ? 'missing' : 'error';
		}
	}

	$effect(() => {
		void session.me?.profile?.id;
		load(id);
	});

	async function playAll(shuffle: boolean): Promise<void> {
		if (!artist) return;
		busy = true;
		try {
			await music.playArtist(artist.id, shuffle);
		} catch {
			/* soitin näyttää virheen */
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>{artist ? `${artist.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

{#if status === 'missing'}
	<div class="page top"><p class="notice">{t.music.notFound}</p></div>
{:else if status === 'error'}
	<div class="page top">
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={() => load(id)}>{t.app.retry}</button>
	</div>
{:else if status === 'ready' && artist}
	<article class="artist">
		<header class="head" class:has-sky={!!backdrop}>
			{#if backdrop}
				<div class="sky" aria-hidden="true"><img src={backdrop} alt="" /></div>
			{/if}
			<div class="page inner">
				<span class="portrait">
					{#if portrait}<img src={portrait} alt="" />{:else}<span class="title-font">{initials}</span>{/if}
				</span>
				<div class="info">
					<h1 class="title-font">{artist.name}</h1>
					<p class="facts">{t.music.albumCount(albums.length)}</p>
					<div class="actions">
						<button class="btn primary" type="button" onclick={() => playAll(false)} disabled={busy || !albums.length} data-autofocus>
							<Icon name="play" />{t.music.playAll}
						</button>
						<button class="btn" type="button" onclick={() => playAll(true)} disabled={busy || !albums.length}>
							<Icon name="shuffle" />{t.music.shuffle}
						</button>
					</div>
				</div>
			</div>
		</header>

		{#if artist.overview}
			<section class="page about">
				<p class="overview" class:open>{artist.overview}</p>
				{#if artist.overview.length > 320}
					<button class="btn quiet" type="button" onclick={() => (open = !open)} aria-expanded={open}>{open ? t.music.less : t.music.more}</button>
				{/if}
			</section>
		{/if}

		<section class="page albums">
			<h2>{t.music.albums}</h2>
			{#if albums.length}
				<div class="grid">
					{#each albums as item (item.id)}
						<AlbumCard {item} fill width={260} showArtist={false} />
					{/each}
				</div>
			{:else}
				<p class="notice">{t.music.noAlbums}</p>
			{/if}
		</section>
	</article>
{:else}
	<div class="page top" aria-busy="true"><div class="ghost"></div></div>
{/if}

<style>
	.top {
		padding-top: 6.4rem;
		display: grid;
		gap: 1rem;
		justify-items: start;
	}

	.ghost {
		width: 10rem;
		aspect-ratio: 1;
		border-radius: 50%;
		background: var(--night-1);
	}

	.head {
		position: relative;
		isolation: isolate;
		padding-top: 6.4rem;
	}

	.head.has-sky {
		min-height: min(56vh, 34rem);
		display: grid;
		align-items: end;
	}

	.sky {
		position: absolute;
		inset: 0;
		z-index: -1;
		overflow: hidden;
		mask-image: linear-gradient(180deg, #000 45%, transparent 100%);
	}

	.sky img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: center 25%;
		opacity: 0.55;
	}

	.inner {
		display: flex;
		align-items: end;
		flex-wrap: wrap;
		gap: 1.2rem clamp(1.2rem, 2.6vw, 2.4rem);
		padding-bottom: 2.2rem;
	}

	.portrait {
		display: grid;
		place-items: center;
		width: clamp(7.5rem, 6rem + 6vw, 12rem);
		aspect-ratio: 1;
		flex: none;
		border-radius: 50%;
		overflow: hidden;
		background: linear-gradient(160deg, var(--night-3), var(--night-1));
		box-shadow: 0 24px 50px -24px rgb(0 0 0 / 0.8);
		font-size: var(--fs-2xl);
		color: var(--frost);
	}

	.portrait img {
		width: 100%;
		height: 100%;
		object-fit: cover;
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
		text-shadow: 0 2px 24px rgb(0 0 0 / 0.35);
	}

	.facts {
		color: var(--frost);
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
		margin-top: 0.9rem;
	}

	.about {
		max-width: 46rem;
		display: grid;
		gap: 0.6rem;
		justify-items: start;
		padding-bottom: 1rem;
	}

	.overview {
		font-family: var(--font-title);
		font-size: var(--fs-l);
		line-height: 1.6;
		color: var(--frost);
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.overview.open {
		display: block;
	}

	.albums h2 {
		font-size: var(--fs-l);
		margin: 0.6rem 0 1rem;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
	}
</style>
