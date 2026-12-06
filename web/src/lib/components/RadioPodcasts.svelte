<script lang="ts">
	import { ApiError, del, get, post } from '$lib/api';
	import { clock } from '$lib/format';
	import { dateLocale, t } from '$lib/i18n';
	import { radiopaja, type Episode, type Podcast } from '$lib/radiopaja.svelte';
	import type { RadioSourceRow } from '$lib/types';
	import Icon from './Icon.svelte';
	import RadioRequests from './RadioRequests.svelte';

	let { requests, onadded }: { requests: RadioSourceRow[]; onadded: () => void } = $props();

	let podcasts = $state<Podcast[]>([]);
	let admin = $state(false);
	let status = $state<'loading' | 'ready' | 'error'>('loading');
	let chosen = $state<Podcast | null>(null);
	let episodes = $state<Episode[] | null>(null);

	let url = $state('');
	let addState = $state<'idle' | 'sending' | 'lisatty' | 'odottaa' | 'exists' | 'toomany' | 'failed'>('idle');
	let addError = $state('');

	async function load(): Promise<void> {
		try {
			const r = await get<{ podcasts: Podcast[]; admin: boolean }>('/api/radio/podcastit');
			podcasts = r.podcasts;
			admin = r.admin;
			status = 'ready';
			if (chosen) chosen = podcasts.find((p) => p.id === chosen?.id) ?? null;
		} catch {
			if (status !== 'ready') status = 'error';
		}
	}

	async function loadEpisodes(p: Podcast): Promise<void> {
		try {
			const r = await get<{ episodes: Episode[] }>(`/api/radio/podcastit/${p.id}/jaksot`);
			if (chosen?.id === p.id) episodes = r.episodes;
		} catch {
			if (chosen?.id === p.id) episodes = [];
		}
	}

	$effect(() => {
		load();
	});

	function choose(p: Podcast | null): void {
		chosen = p;
		episodes = null;
		if (p) loadEpisodes(p);
	}

	// Jaksolista päivittyy, kun kuuntelu pysähtyy (jatka-kohta näkyy oikein).
	$effect(() => {
		if (chosen && radiopaja.phase === 'paused') loadEpisodes(chosen);
	});

	async function add(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (addState === 'sending' || !url.trim()) return;
		addState = 'sending';
		addError = '';
		try {
			const r = await post<{ status: string; exists?: boolean }>('/api/radio/podcastit', { url: url.trim() });
			addState = r.exists ? 'exists' : r.status === 'lisatty' ? 'lisatty' : 'odottaa';
			url = '';
			onadded();
			if (r.status === 'lisatty') load();
		} catch (err) {
			addState = err instanceof ApiError && err.status === 429 ? 'toomany' : 'failed';
			if (err instanceof ApiError && err.status === 400) addError = String(err.data?.message ?? '');
		}
	}

	async function remove(p: Podcast): Promise<void> {
		if (!confirm(t.radiopaja.confirmRemove(p.title))) return;
		try {
			await del(`/api/admin/radio/podcastit/${p.id}`);
			if (radiopaja.kind === 'podcast' && radiopaja.subtitle === p.title) radiopaja.stop();
			choose(null);
			load();
		} catch {
			/* ei muutosta */
		}
	}

	function day(ts: number): string {
		return ts ? new Date(ts * 1000).toLocaleDateString(dateLocale, { day: 'numeric', month: 'numeric', year: 'numeric' }) : '';
	}

	const addText = $derived(
		{
			idle: '',
			sending: t.radiopaja.adding,
			lisatty: t.radiopaja.sentAdded,
			odottaa: t.radiopaja.sentPending,
			exists: t.radiopaja.exists,
			toomany: t.radiopaja.tooMany,
			failed: addError || t.radiopaja.failed
		}[addState]
	);
</script>

{#if chosen}
	<section class="detail" aria-labelledby="podcast-otsikko" data-podcast={chosen.id}>
		<button type="button" class="btn quiet back" onclick={() => choose(null)}><Icon name="back" />{t.radiopaja.back}</button>
		<div class="top">
			<div class="cover big">
				{#if chosen.hasCover}<img src={`/api/radio/podcastit/${chosen.id}/kansi`} alt="" onerror={(e) => ((e.currentTarget as HTMLImageElement).style.visibility = 'hidden')} />{:else}<Icon name="audio" size="2em" />{/if}
			</div>
			<div class="info">
				<h2 id="podcast-otsikko">{chosen.title}</h2>
				{#if chosen.author}<p class="meta">{chosen.author}</p>{/if}
				{#if chosen.description}<p class="desc">{chosen.description}</p>{/if}
				{#if admin}
					<button type="button" class="btn quiet" onclick={() => chosen && remove(chosen)} data-podcast-remove><Icon name="trash" />{t.radiopaja.removePodcast}</button>
				{/if}
			</div>
		</div>
		{#if episodes === null}
			<p class="meta" role="status">{t.app.loading}</p>
		{:else if !episodes.length}
			<p class="meta">{t.radiopaja.noEpisodes}</p>
		{:else}
			<ul class="episodes" data-episodes>
				{#each episodes as ep (ep.id)}
					{@const on = radiopaja.kind === 'podcast' && radiopaja.episodeId === ep.id}
					<li class:on class:played={ep.played} data-episode={ep.id}>
						<button
							type="button"
							class="icon-btn play"
							disabled={!ep.ready}
							aria-label={on && radiopaja.playing ? t.radiopaja.pause : t.radiopaja.play}
							onclick={() => (on ? radiopaja.toggle() : chosen && radiopaja.playEpisode(ep, chosen))}
							data-episode-play={ep.id}
						>
							<Icon name={on && radiopaja.playing ? 'pause' : 'play'} size="1.2em" />
						</button>
						<div class="ep-text">
							<span class="ep-title">{ep.title}</span>
							<span class="meta">
								{day(ep.published)}{ep.duration ? ` · ${clock(ep.duration)}` : ''}
								{#if !ep.ready}
									· {ep.state === 'downloading' || ep.state === 'new' ? t.radiopaja.downloading : t.radiopaja.notReady}
								{:else if ep.played}
									· {t.radiopaja.played}
								{:else if ep.position > 5}
									· {t.radiopaja.resume(clock(ep.position))}
								{/if}
							</span>
							{#if ep.ready && ep.duration && ep.position > 5 && !ep.played}
								<span class="progress" style:--p={Math.min(1, ep.position / ep.duration)}></span>
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		{/if}
	</section>
{:else}
	<section class="list" aria-labelledby="podcastit" data-podcasts={status}>
		<h2 id="podcastit">{t.radiopaja.tabs.podcastit}</h2>
		{#if status === 'loading'}
			<p class="meta" role="status">{t.app.loading}</p>
		{:else if status === 'error'}
			<p class="notice error">{t.radiopaja.loadFailed}</p>
		{:else if !podcasts.length}
			<p class="meta">{t.radiopaja.noPodcasts}</p>
		{:else}
			<ul class="grid">
				{#each podcasts as p (p.id)}
					<li>
						<button type="button" class="card" onclick={() => choose(p)} data-podcast-open={p.id}>
							<div class="cover">
								{#if p.hasCover}<img src={`/api/radio/podcastit/${p.id}/kansi`} alt="" loading="lazy" onerror={(e) => ((e.currentTarget as HTMLImageElement).style.visibility = 'hidden')} />{:else}<Icon name="audio" size="2em" />{/if}
							</div>
							<span class="title">{p.title}</span>
							<span class="meta">{p.error ? t.radiopaja.feedError : t.radiopaja.episodes(p.ready)}</span>
						</button>
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<section class="add" aria-labelledby="lisaa-podcast" data-radio-add-podcast>
		<h2 id="lisaa-podcast"><Icon name="plus" />{t.radiopaja.addPodcast}</h2>
		<p class="meta">{t.radiopaja.podcastHint}</p>
		<form class="row" onsubmit={add}>
			<label>
				<span>{t.radiopaja.feedUrl}</span>
				<input type="url" bind:value={url} maxlength="2000" required placeholder="https://" autocomplete="off" data-podcast-url />
			</label>
			<button class="btn" type="submit" disabled={addState === 'sending'} data-podcast-add><Icon name="plus" />{t.radiopaja.add}</button>
		</form>
		<p class="state" class:error={addState === 'failed' || addState === 'toomany'} aria-live="polite" data-podcast-add-state={addState}>{addText}</p>
		<RadioRequests rows={requests} kind="podcast" />
	</section>
{/if}

<style>
	.icon-btn {
		display: grid;
		place-items: center;
		flex: none;
		width: 2.6rem;
		height: 2.6rem;
		padding: 0;
		border: 0;
		border-radius: 50%;
		background: none;
		color: var(--frost);
		cursor: pointer;
	}

	.icon-btn:hover:not(:disabled) {
		color: var(--snow);
		background: var(--night-2);
	}

	.icon-btn:disabled {
		opacity: 0.35;
		cursor: default;
	}

	.icon-btn:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 2px;
	}

	.icon-btn.play {
		background: var(--snow);
		color: var(--night-0);
	}

	.icon-btn.play:hover:not(:disabled) {
		background: var(--sun);
		color: var(--sun-ink);
	}

	section {
		display: grid;
		gap: 0.7rem;
		margin-bottom: 2.2rem;
	}

	h2 {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		font-size: var(--fs-l);
	}

	.meta {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.grid {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr));
		gap: 1rem;
	}

	.card {
		display: grid;
		gap: 0.35rem;
		width: 100%;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		text-align: left;
		cursor: pointer;
	}

	.card:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 4px;
		border-radius: 10px;
	}

	.cover {
		display: grid;
		place-items: center;
		aspect-ratio: 1;
		border-radius: 10px;
		overflow: hidden;
		background: var(--night-2);
		color: var(--frost);
	}

	.cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.cover.big {
		width: 9rem;
		flex: none;
	}

	.title {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
	}

	.back {
		justify-self: start;
	}

	.top {
		display: flex;
		gap: 1.2rem;
		align-items: start;
	}

	.info {
		display: grid;
		gap: 0.4rem;
		min-width: 0;
		justify-items: start;
	}

	.desc {
		max-width: 52rem;
		color: var(--frost);
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.episodes {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
		max-width: 60rem;
	}

	.episodes li {
		display: flex;
		align-items: center;
		gap: 0.8rem;
		padding: 0.5rem 0.7rem;
		border-radius: 10px;
		border: 1px solid var(--line);
	}

	.episodes li.on {
		border-color: var(--sun);
	}

	.episodes li.played .ep-title {
		color: var(--frost);
	}

	.ep-text {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
		flex: 1;
	}

	.ep-title {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.progress {
		height: 3px;
		border-radius: 2px;
		background: linear-gradient(90deg, var(--sun) calc(var(--p) * 100%), var(--line) calc(var(--p) * 100%));
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 0.8rem;
		max-width: 52rem;
	}

	.row label {
		display: grid;
		gap: 0.3rem;
		flex: 1 1 18rem;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.row input {
		min-height: 2.8rem;
		padding: 0 0.8rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-1);
		font-size: var(--fs-m);
	}

	.row input:focus-visible {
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

	@media (max-width: 560px) {
		.top {
			flex-direction: column;
		}
	}
</style>
