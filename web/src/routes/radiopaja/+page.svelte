<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { ApiError, get, post } from '$lib/api';
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { RadioSourceRow, SongWishRow } from '$lib/types';
	import Icon from '$lib/components/Icon.svelte';
	import MusicLibrary from '$lib/components/MusicLibrary.svelte';
	import RadioLive from '$lib/components/RadioLive.svelte';
	import RadioPodcasts from '$lib/components/RadioPodcasts.svelte';

	const TABS = ['kappaleet', 'live', 'podcastit'] as const;
	type Tab = (typeof TABS)[number];

	// Deplex 0.15: osiot valitaan asennuksessa erikseen (nauhoitin, live-radio, podcastit); näytetään vain valitut.
	const tabs = $derived(
		TABS.filter((id) => (id === 'kappaleet' ? session.songWishes : id === 'live' ? session.radioLive : session.radioPodcasts))
	);
	const tab = $derived<Tab>(
		tabs.includes(page.url.searchParams.get('osio') as Tab) ? (page.url.searchParams.get('osio') as Tab) : (tabs[0] ?? 'kappaleet')
	);
	const profile = $derived(session.me?.profile ?? null);
	const allowed = $derived(session.radio && !!profile && profile.kind !== 'child');
	const library = $derived(catalog.libraries.find((l) => l.radio));

	let requests = $state<RadioSourceRow[]>([]);
	let loadedFor = '';

	async function loadRequests(): Promise<void> {
		try {
			requests = (await get<{ requests: RadioSourceRow[] }>('/api/radio/pyynnot')).requests;
		} catch {
			/* lista on lisätieto */
		}
	}

	$effect(() => {
		const pid = profile?.id ?? '';
		if (!allowed || loadedFor === pid) return;
		loadedFor = pid;
		loadRequests();
		if (session.songWishes) loadOwnSongs();
	});

	function choose(next: Tab): void {
		const url = new URL(page.url);
		url.search = '';
		if (next !== tabs[0]) url.searchParams.set('osio', next);
		goto(url, { keepFocus: true, noScroll: true });
	}

	// Kappaletoive (sama kuin haussa): kappale nauhoitetaan radiosta Radiopajaan.
	let songArtist = $state('');
	let songTitle = $state('');
	let songState = $state<'idle' | 'sending' | 'sent' | 'exists' | 'failed' | 'toomany'>('idle');
	let ownSongs = $state<SongWishRow[]>([]);

	async function loadOwnSongs(): Promise<void> {
		try {
			ownSongs = (await get<{ wishes: SongWishRow[] }>('/api/radiotoiveet/omat')).wishes;
		} catch {
			/* lisätieto */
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

	const openSongs = $derived(ownSongs.filter((w) => w.status === 'radiossa'));
</script>

<svelte:head><title>{t.radiopaja.title} · {session.appName}</title></svelte:head>

<div class="page radiopaja" data-radiopaja={tab}>
	<header class="top">
		<h1>{library?.name ?? t.radiopaja.title}</h1>
		<p class="intro">{t.radiopaja.intro}</p>
	</header>

	{#if !session.radio}
		<p class="notice">{t.radiopaja.off}</p>
	{:else if !allowed}
		<p class="notice">{t.radiopaja.childOnly}</p>
	{:else if tabs.length === 0}
		<p class="notice">{t.radiopaja.off}</p>
	{:else}
		<div class="tabs" role="tablist" aria-label={t.radiopaja.title}>
			{#each tabs as id (id)}
				<button type="button" role="tab" class="tab" aria-selected={tab === id} class:active={tab === id} onclick={() => choose(id)} data-radiopaja-tab={id}>
					<Icon name={id === 'kappaleet' ? 'musiikki' : id === 'live' ? 'live' : 'audio'} />{t.radiopaja.tabs[id]}
				</button>
			{/each}
		</div>

		<div class="panel" role="tabpanel">
			{#if tab === 'kappaleet'}
				<!-- Deplex 0.15: toivelomake vain, kun nauhoitus on käytössä (DEPLEX_RADIO_RECORDING). -->
				{#if session.songWishes}
				<section class="song-wish" aria-labelledby="kappaletoive" data-song-wish>
					<h2 id="kappaletoive"><Icon name="wish" />{t.songs.title}</h2>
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
						{{ idle: '', sending: t.songs.sending, sent: t.songs.sent, exists: t.songs.exists, failed: t.songs.failed, toomany: t.songs.tooMany }[songState]}
					</p>
					{#if openSongs.length}
						<ul class="open-songs" data-open-songs>
							{#each openSongs as w (w.id)}
								<li><span>{w.title}</span><span class="hint">{w.phase ?? t.songs.statuses.radiossa}</span></li>
							{/each}
						</ul>
					{/if}
				</section>
				{/if}
				{#if library}
					<MusicLibrary {library} />
				{:else}
					<p class="hint">{t.radiopaja.noLibrary}</p>
				{/if}
			{:else if tab === 'live'}
				<RadioLive {requests} onadded={loadRequests} />
			{:else if tab === 'podcastit'}
				<RadioPodcasts {requests} onadded={loadRequests} />
			{/if}
		</div>
	{/if}
</div>

<style>
	.radiopaja {
		padding-top: 6.4rem;
		display: grid;
		align-content: start;
		gap: 1.2rem;
	}

	.top {
		display: grid;
		gap: 0.3rem;
	}

	.intro,
	.hint {
		color: var(--frost);
		font-size: var(--fs-s);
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
		gap: 0.45rem;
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

	.panel {
		display: grid;
		gap: 1.4rem;
	}

	.song-wish {
		display: grid;
		gap: 0.6rem;
		max-width: 52rem;
	}

	.song-wish h2 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-size: var(--fs-l);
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

	.state {
		min-height: 1.2em;
		font-size: var(--fs-s);
		color: var(--lichen);
	}

	.state.error {
		color: var(--lingon);
	}

	.open-songs {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.3rem;
	}

	.open-songs li {
		display: flex;
		justify-content: space-between;
		gap: 0.8rem;
		padding: 0.35rem 0.6rem;
		border-radius: 8px;
		border: 1px solid var(--line);
	}
</style>
