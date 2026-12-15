<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { ApiError, get, post } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import { music } from '$lib/music.svelte';
	import type { Item, PersonHit, SongWishRow, Wish, WishRow } from '$lib/types';
	import AlbumCard from '$lib/components/AlbumCard.svelte';
	import ArtistCard from '$lib/components/ArtistCard.svelte';
	import PersonCard from '$lib/components/PersonCard.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Poster from '$lib/components/Poster.svelte';
	import TekoalyVinkit from '$lib/components/TekoalyVinkit.svelte';
	import Thumb from '$lib/components/Thumb.svelte';
	import TrackList from '$lib/components/TrackList.svelte';

	interface Results {
		items: Item[];
		albums?: Item[];
		tracks?: Item[];
		artists?: Item[];
		/** 1.2: henkilöt, joilla on profiilille näkyviä nimikkeitä. */
		people?: PersonHit[];
	}

	let input = $state<HTMLInputElement>();
	let term = $state(page.url.searchParams.get('q') ?? '');
	let results = $state<Item[]>([]);
	let albums = $state<Item[]>([]);
	let tracks = $state<Item[]>([]);
	let artists = $state<Item[]>([]);
	let people = $state<PersonHit[]>([]);
	// 0.38.0: tekoälyn merkityshaku (vain kun palvelimella on tekoäly ja profiili ei ole kytkenyt sitä pois).
	let merkitys = $state<Item[]>([]);
	let merkitysHakee = $state(false);
	let merkitysValmistuu = $state(false);
	let searched = $state('');
	let status = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
	let timer: ReturnType<typeof setTimeout> | undefined;
	let seq = 0;

	// beta.18: toiveet Seerriin. Haku kulkee rinnakkain kirjastohaun kanssa.
	let wishes = $state<Wish[]>([]);
	let wishStatus = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
	/** Lähetetyn toiveen tila korttikohtaisesti (`movie:123`). */
	let sent = $state<Record<string, 'sending' | 'pending' | 'approved' | 'exists' | 'failed' | 'toomany'>>({});
	let wishSeq = 0;
	const libraryIds = $derived(new Set(results.map((i) => i.id.replace(/-/g, ''))));
	const wishList = $derived(
		wishes.filter((w) => !(w.status === 'available' && w.itemId && libraryIds.has(w.itemId.replace(/-/g, '')))).slice(0, 18)
	);

	const key = (w: Wish): string => `${w.type}:${w.tmdbId}`;

	// beta.19: profiilin omat toiveet tiloineen (näkyy, kun hakusana on tyhjä).
	let own = $state<WishRow[]>([]);
	let ownLoadedFor = '';

	async function loadOwn(): Promise<void> {
		try {
			own = (await get<{ wishes: WishRow[] }>('/api/toiveet/omat')).wishes;
		} catch {
			/* lisätieto: virhe ei näy */
		}
	}

	$effect(() => {
		const pid = session.me?.profile?.id ?? '';
		if (!session.wishes || !pid || ownLoadedFor === pid) return;
		ownLoadedFor = pid;
		loadOwn();
	});

	async function searchWishes(q: string): Promise<void> {
		const mine = ++wishSeq;
		if (!session.wishes || q.length < 2) {
			wishes = [];
			wishStatus = 'idle';
			return;
		}
		wishStatus = 'loading';
		try {
			const r = await get<{ results: Wish[] }>(`/api/toiveet/haku?q=${encodeURIComponent(q)}`);
			if (mine !== wishSeq) return;
			wishes = r.results;
			wishStatus = 'ready';
		} catch {
			if (mine === wishSeq) wishStatus = 'error';
		}
	}

	async function wish(w: Wish): Promise<void> {
		const k = key(w);
		if (sent[k] && sent[k] !== 'failed') return;
		sent[k] = 'sending';
		try {
			const r = await post<{ status: 'pending' | 'approved' | 'exists' }>('/api/toiveet', { type: w.type, tmdbId: w.tmdbId, title: w.title });
			sent[k] = r.status;
			loadOwn();
		} catch (e) {
			sent[k] = e instanceof ApiError && e.status === 429 ? 'toomany' : 'failed';
		}
	}

	function wishState(w: Wish): string | null {
		const s = sent[key(w)];
		if (s === 'sending') return t.search.wishSending;
		if (s === 'pending') return t.search.wishPending;
		if (s === 'approved') return t.search.wishApproved;
		if (s === 'exists') return t.search.wishExists;
		if (w.status === 'requested') return t.search.wishRequested;
		if (w.status === 'available') return t.search.inLibrary;
		if (w.status === 'blocked') return t.search.blocked;
		return null;
	}

	function canWish(w: Wish): boolean {
		const s = sent[key(w)];
		if (s && s !== 'failed') return false;
		return w.status === 'none' || w.status === 'partial';
	}

	// 1.8: kappaletoiveet Radiopajaan (ei lapsiprofiileille: Radiopaja-kirjasto ei näy niille).
	const songsOn = $derived(session.songWishes && !!session.me?.profile && session.me.profile.kind !== 'child');
	let songArtist = $state('');
	let songTitle = $state('');
	let songState = $state<'idle' | 'sending' | 'sent' | 'exists' | 'failed' | 'toomany'>('idle');
	let ownSongs = $state<SongWishRow[]>([]);
	let songsLoadedFor = '';

	async function loadOwnSongs(): Promise<void> {
		try {
			ownSongs = (await get<{ wishes: SongWishRow[] }>('/api/radiotoiveet/omat')).wishes;
		} catch {
			/* lisätieto: virhe ei näy */
		}
	}

	$effect(() => {
		const pid = session.me?.profile?.id ?? '';
		if (!songsOn || !pid || songsLoadedFor === pid) return;
		songsLoadedFor = pid;
		loadOwnSongs();
	});

	/** Uusi hakusana muodossa "Esittäjä - Kappale" täyttää tyhjät kentät (vain haettaessa, ei kirjoitettaessa kenttiin). */
	function prefillSong(q: string): void {
		const m = q.match(/^(.+?)\s+[-–—]\s+(.+)$/);
		if (m && !songArtist.trim() && !songTitle.trim()) {
			songArtist = m[1].slice(0, 120);
			songTitle = m[2].slice(0, 160);
		}
	}

	async function sendSong(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (songState === 'sending' || !songArtist.trim() || !songTitle.trim()) return;
		songState = 'sending';
		try {
			const r = await post<{ status: string }>('/api/radiotoiveet', { artist: songArtist.trim(), title: songTitle.trim() });
			songState = r.status === 'exists' ? 'exists' : 'sent';
			if (r.status !== 'exists') {
				songArtist = '';
				songTitle = '';
			}
			loadOwnSongs();
		} catch (err) {
			songState = err instanceof ApiError && err.status === 429 ? 'toomany' : 'failed';
		}
	}

	const titles = $derived(results.filter((i) => i.type !== 'episode'));
	const episodes = $derived(results.filter((i) => i.type === 'episode'));
	const merkitysUudet = $derived(merkitys.filter((m) => !titles.some((x) => x.id === m.id)));
	const nothing = $derived(
		!results.length && !albums.length && !tracks.length && !artists.length && !people.length && !merkitysUudet.length && !merkitysHakee
	);

	// Istunto voi valmistua vasta haun jälkeen (sivu avattu suoraan osoitteella): haetaan, kun tekoäly tulee käyttöön.
	let tekoalyOli = false;
	$effect(() => {
		const on = !!session.me?.ai?.search;
		if (on && !tekoalyOli) untrack(() => searched.length >= 3 && !merkitysHakee && !merkitys.length && haeMerkitys(searched, seq));
		tekoalyOli = on;
	});

	async function haeMerkitys(q: string, mine: number): Promise<void> {
		merkitys = [];
		merkitysValmistuu = false;
		if (!session.me?.ai?.search || q.length < 3) return;
		merkitysHakee = true;
		try {
			const r = await get<{ enabled: boolean; items: Item[]; indexing?: boolean }>(`/api/haku/merkitys?q=${encodeURIComponent(q)}`);
			if (mine === seq) {
				merkitys = r.items ?? [];
				merkitysValmistuu = !!r.indexing;
			}
		} catch {
			/* merkityshaku on lisä: tavallinen haku riittää */
		} finally {
			if (mine === seq) merkitysHakee = false;
		}
	}

	async function search(q: string): Promise<void> {
		const mine = ++seq;
		const trimmed = q.trim();
		searchWishes(trimmed);
		if (songsOn) prefillSong(trimmed);
		if (trimmed.length < 2) {
			results = [];
			albums = [];
			tracks = [];
			artists = [];
			people = [];
			merkitys = [];
			merkitysHakee = false;
			searched = '';
			status = 'idle';
			return;
		}
		status = 'loading';
		haeMerkitys(trimmed, mine);
		try {
			const r = await get<Results>(`/api/search?q=${encodeURIComponent(trimmed)}`);
			if (mine !== seq) return;
			results = r.items;
			albums = r.albums ?? [];
			tracks = r.tracks ?? [];
			artists = r.artists ?? [];
			people = r.people ?? [];
			searched = trimmed;
			status = 'ready';
		} catch {
			if (mine === seq) status = 'error';
		}
	}

	function onInput(): void {
		clearTimeout(timer);
		timer = setTimeout(() => {
			search(term);
			const url = new URL(page.url);
			if (term.trim()) url.searchParams.set('q', term.trim());
			else url.searchParams.delete('q');
			goto(url, { replaceState: true, keepFocus: true, noScroll: true });
		}, 280);
	}

	onMount(() => {
		input?.focus();
		if (term) search(term);
		return () => clearTimeout(timer);
	});
</script>

<svelte:head>
	<title>{t.search.label} – {session.appName}</title>
</svelte:head>

<div class="page search">
	<form role="search" onsubmit={(e) => e.preventDefault()}>
		<label class="box">
			<span class="visually-hidden">{t.search.label}</span>
			<Icon name="search" size="1.4em" />
			<input
				bind:this={input}
				bind:value={term}
				oninput={onInput}
				type="search"
				enterkeyhint="search"
				autocomplete="off"
				spellcheck="false"
				placeholder={t.search.placeholder}
			/>
		</label>
	</form>

	<div aria-live="polite">
		{#if status === 'idle'}
			<p class="hint">{t.search.hint}</p>
			{#if session.me?.aiChat?.tips}<TekoalyVinkit />{/if}
			{#if session.wishes && own.length}
				<section class="own" aria-labelledby="omat-toiveet" data-own-wishes>
					<h2 id="omat-toiveet"><Icon name="wish" />{t.wishes.ownTitle}</h2>
					<ul>
						{#each own as w (w.id)}
							<li class={`st-${w.status}`} data-own-wish={w.status}>
								<div class="mini-cover">
									{#if w.poster}<img src={w.poster} alt="" loading="lazy" />{:else}<Icon name={w.type === 'series' ? 'series' : 'film'} />{/if}
								</div>
								<div class="own-text">
									<span class="own-title">{w.title}{w.year ? ` (${w.year})` : ''}</span>
									<span class="own-status">{t.wishes.ownStatuses[w.status] ?? w.status}</span>
									{#if w.status === 'hylatty' && w.reason}<span class="own-reason">{t.wishes.reasonLabel(w.reason)}</span>{/if}
								</div>
								{#if w.status === 'kirjastossa' && w.itemId}
									<a class="btn quiet" href={`/kohde/${w.itemId}`}><Icon name="play" />{t.wishes.watch}</a>
								{/if}
							</li>
						{/each}
					</ul>
				</section>
			{/if}
			{#if songsOn && ownSongs.length}
				<section class="own" aria-labelledby="omat-kappaleet" data-own-songs>
					<h2 id="omat-kappaleet"><Icon name="wish" />{t.songs.ownTitle}</h2>
					<ul>
						{#each ownSongs as w (w.id)}
							<li class={`st-${w.status}`} data-own-song={w.status}>
								<div class="mini-cover square"><Icon name="musiikki" /></div>
								<div class="own-text">
									<span class="own-title">{w.title}</span>
									<span class="own-status">{w.status === 'radiossa' && w.phase ? w.phase : (t.songs.statuses[w.status] ?? w.status)}</span>
									{#if (w.status === 'hylatty' || w.status === 'ei_loytynyt') && w.reason}<span class="own-reason">{t.wishes.reasonLabel(w.reason)}</span>{/if}
								</div>
								{#if w.status === 'kirjastossa' && w.itemId}
									<a class="btn quiet" href={`/albumi/${w.itemId}`}><Icon name="play" />{t.songs.listen}</a>
								{/if}
							</li>
						{/each}
					</ul>
				</section>
			{/if}
		{:else if status === 'error'}
			<p class="notice error">{t.app.offline}</p>
		{:else if status === 'ready' && nothing}
			<p class="hint">{t.search.none(searched)}</p>
		{/if}
	</div>

	{#if titles.length}
		<section>
			<h2>{t.search.titles}</h2>
			<div class="grid">
				{#each titles as item (item.id)}
					<Poster {item} fill width={260} />
				{/each}
			</div>
		</section>
	{/if}

	{#if merkitysValmistuu && status === 'ready'}
		<p class="muted small" data-haku-merkitys-valmistuu>{t.search.meaningIndexing}</p>
	{/if}
	{#if merkitysUudet.length}
		<section data-haku-merkitys>
			<h2>{t.search.meaning}</h2>
			<p class="muted small merkitys-ohje">{t.search.meaningNote}</p>
			<div class="grid">
				{#each merkitysUudet as item (item.id)}
					<Poster {item} fill width={260} />
				{/each}
			</div>
		</section>
	{/if}

	{#if people.length}
		<section data-haku-henkilot>
			<h2>{t.henkilo.henkilot}</h2>
			<div class="people">
				{#each people as p (p.id)}
					<PersonCard id={p.id} name={p.name} image={p.image} fill />
				{/each}
			</div>
		</section>
	{/if}

	{#if episodes.length}
		<section class="eps">
			<h2>{t.item.episodes}</h2>
			<div class="ep-grid">
				{#each episodes as item (item.id)}
					<Thumb {item} play={false} />
				{/each}
			</div>
		</section>
	{/if}

	{#if artists.length}
		<section>
			<h2>{t.music.artists}</h2>
			<div class="people">
				{#each artists as item (item.id)}
					<ArtistCard {item} fill />
				{/each}
			</div>
		</section>
	{/if}

	{#if albums.length}
		<section>
			<h2>{t.music.albums}</h2>
			<div class="grid">
				{#each albums as item (item.id)}
					<AlbumCard {item} fill width={260} />
				{/each}
			</div>
		</section>
	{/if}

	{#if tracks.length}
		<section class="songs">
			<h2>{t.music.tracks}</h2>
			<TrackList {tracks} showCover showAlbum onplay={(i) => music.play(tracks, i)} />
		</section>
	{/if}

	{#if songsOn}
		<section class="song-wish" aria-labelledby="kappaletoive" data-song-wish>
			<h2 id="kappaletoive"><Icon name="musiikki" />{t.songs.title}</h2>
			<p class="hint">{t.songs.hint}</p>
			<form class="song-form" onsubmit={sendSong}>
				<label>
					<span>{t.songs.artist}</span>
					<input bind:value={songArtist} maxlength="120" autocomplete="off" required data-song-artist />
				</label>
				<label>
					<span>{t.songs.song}</span>
					<input bind:value={songTitle} maxlength="160" autocomplete="off" required data-song-title />
				</label>
				<button class="btn" type="submit" disabled={songState === 'sending'} data-song-send><Icon name="wish" />{t.songs.send}</button>
			</form>
			<p class="state" class:error={songState === 'failed' || songState === 'toomany'} aria-live="polite" data-song-state={songState}>
				{songState === 'sending'
					? t.songs.sending
					: songState === 'sent'
						? t.songs.sent
						: songState === 'exists'
							? t.songs.exists
							: songState === 'failed'
								? t.songs.failed
								: songState === 'toomany'
									? t.songs.tooMany
									: ''}
			</p>
		</section>
	{/if}

	{#if session.wishes && wishStatus !== 'idle'}
		<section class="wishes" aria-labelledby="toiveet" data-wishes>
			<h2 id="toiveet"><Icon name="wish" />{t.search.wishes}</h2>
			<p class="hint">{t.search.wishHint}</p>
			{#if wishStatus === 'loading' && !wishList.length}
				<p class="hint" aria-live="polite">{t.search.wishLoading}</p>
			{:else if wishStatus === 'error'}
				<p class="hint">{t.search.wishError}</p>
			{:else if wishStatus === 'ready' && !wishList.length}
				<p class="hint">{t.search.wishNone}</p>
			{/if}
			<ul class="wish-grid">
				{#each wishList as w (key(w))}
					<li class="wish" data-wish={key(w)}>
						<div class="cover">
							{#if w.poster}
								<img src={w.poster} alt="" loading="lazy" />
							{:else}
								<Icon name={w.type === 'series' ? 'series' : 'film'} size="2.4em" />
							{/if}
						</div>
						<div class="info">
							<h3>{w.title}</h3>
							<p class="meta">
								{w.type === 'series' ? t.search.series : t.search.movie}{w.year ? ` · ${w.year}` : ''}{w.originalTitle ? ` · ${w.originalTitle}` : ''}
							</p>
							{#if w.overview}<p class="overview">{w.overview}</p>{/if}
							{#if w.status === 'partial' && !sent[key(w)]}<p class="meta">{t.search.partial}</p>{/if}
							<div class="act" aria-live="polite">
								{#if w.status === 'available' && w.itemId}
									<a class="btn quiet" href={`/kohde/${w.itemId}`}>{t.search.inLibrary}</a>
								{:else if canWish(w)}
									<button class="btn" type="button" onclick={() => wish(w)} aria-label={t.search.wishLabel(w.title)} data-wish-button>
										<Icon name="wish" />{t.search.wish}
									</button>
								{/if}
								{#if wishState(w) && !(w.status === 'available' && w.itemId)}
									<span class="state" data-wish-state>{wishState(w)}</span>
								{/if}
								{#if sent[key(w)] === 'failed'}<span class="state error">{t.search.wishFailed}</span>{/if}
								{#if sent[key(w)] === 'toomany'}<span class="state error">{t.search.wishTooMany}</span>{/if}
							</div>
						</div>
					</li>
				{/each}
			</ul>
		</section>
	{/if}
</div>

<style>
	.search {
		padding-top: 6.4rem;
		display: grid;
		gap: 2rem;
		align-content: start;
	}

	.box {
		display: flex;
		align-items: center;
		gap: 0.9rem;
		max-width: 46rem;
		padding: 0 1.1rem;
		border-radius: 12px;
		border: 1px solid var(--line);
		background: var(--night-1);
		color: var(--frost);
	}

	.box:focus-within {
		border-color: var(--sun);
		box-shadow: 0 0 0 3px var(--sun-soft);
	}

	input {
		flex: 1;
		min-width: 0;
		min-height: 3.6rem;
		border: 0;
		background: transparent;
		color: var(--snow);
		font-size: var(--fs-l);
	}

	input:focus-visible {
		outline: none;
	}

	input::placeholder {
		color: var(--mist);
	}

	.hint {
		color: var(--frost);
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
	}

	section h2 {
		font-size: var(--fs-l);
		margin-bottom: 0.9rem;
	}

	.people {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(clamp(6.6rem, 5rem + 5vw, 10.5rem), 1fr));
		gap: 1.6rem clamp(0.9rem, 1.6vw, 1.6rem);
	}

	.songs {
		max-width: 64rem;
	}

	.ep-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--thumb-w), 1fr));
		gap: 1.6rem clamp(0.9rem, 1.6vw, 1.6rem);
	}

	.ep-grid :global(.thumb) {
		width: auto;
	}

	/* beta.19: omat toiveet */
	.own {
		display: grid;
		gap: 0.8rem;
		margin-top: 1.6rem;
		max-width: 52rem;
	}

	.own h2 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-size: var(--fs-l);
	}

	.own ul {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.5rem;
	}

	.own li {
		display: flex;
		align-items: center;
		gap: 0.9rem;
		padding: 0.5rem 0.7rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-1);
		border-left: 3px solid var(--sun);
	}

	.own li.st-hylatty {
		border-left-color: var(--lingon);
	}

	.own li.st-kirjastossa {
		border-left-color: var(--lichen);
	}

	.mini-cover {
		width: 2.6rem;
		aspect-ratio: 2 / 3;
		border-radius: 4px;
		overflow: hidden;
		background: var(--night-2);
		display: grid;
		place-items: center;
		color: var(--mist);
		flex: none;
	}

	.mini-cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.own-text {
		flex: 1;
		display: grid;
		min-width: 0;
	}

	.own-title {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.own-status,
	.own-reason {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	/* 1.8: kappaletoive */
	.song-wish {
		display: grid;
		gap: 0.6rem;
		max-width: 52rem;
	}

	.song-wish h2 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.song-form {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 0.8rem;
	}

	.song-form label {
		display: grid;
		gap: 0.3rem;
		flex: 1 1 14rem;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.song-form input {
		min-height: 2.8rem;
		padding: 0 0.8rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-1);
		font-size: var(--fs-m);
	}

	.song-form input:focus-visible {
		outline: none;
		border-color: var(--sun);
		box-shadow: 0 0 0 3px var(--sun-soft);
	}

	.mini-cover.square {
		aspect-ratio: 1;
	}

	.own li.st-ei_loytynyt {
		border-left-color: var(--lingon);
	}

	/* beta.18: toiveet */
	.wishes h2 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.wishes > .hint {
		max-width: 52rem;
		margin-bottom: 1rem;
	}

	.wish-grid {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 26rem), 1fr));
		gap: 1.1rem;
	}

	.wish {
		display: grid;
		grid-template-columns: 6.4rem 1fr;
		gap: 1rem;
		padding: 0.8rem;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--night-1);
	}

	.cover {
		aspect-ratio: 2 / 3;
		border-radius: 8px;
		overflow: hidden;
		background: var(--night-2);
		display: grid;
		place-items: center;
		color: var(--mist);
	}

	.cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}

	.info {
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
		min-width: 0;
	}

	.info h3 {
		font-size: var(--fs-m);
		line-height: 1.25;
	}

	.meta {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.overview {
		color: var(--frost);
		font-size: var(--fs-s);
		display: -webkit-box;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.act {
		margin-top: auto;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem;
		padding-top: 0.4rem;
	}

	.state {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.state.error {
		color: var(--lingon);
	}
</style>
