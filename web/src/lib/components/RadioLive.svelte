<script lang="ts">
	import { ApiError, del, get, post } from '$lib/api';
	import { t } from '$lib/i18n';
	import { radiopaja, type GuideChannel } from '$lib/radiopaja.svelte';
	import type { RadioSourceRow } from '$lib/types';
	import Icon from './Icon.svelte';
	import RadioRequests from './RadioRequests.svelte';

	let { requests, onadded }: { requests: RadioSourceRow[]; onadded: () => void } = $props();

	interface SearchHit {
		name: string;
		url: string;
		country: string | null;
		codec: string | null;
		bitrate: number | null;
		added: boolean;
		approvedHost: boolean;
	}

	let channels = $state<GuideChannel[]>([]);
	let admin = $state(false);
	let status = $state<'loading' | 'ready' | 'error'>('loading');
	let open = $state<number | null>(null);

	let url = $state('');
	let name = $state('');
	let addState = $state<'idle' | 'sending' | 'lisatty' | 'odottaa' | 'exists' | 'toomany' | 'failed'>('idle');
	let addError = $state('');

	let term = $state('');
	let hits = $state<SearchHit[] | null>(null);
	let searching = $state(false);
	let hitState = $state<Record<string, string>>({});

	async function load(): Promise<void> {
		try {
			const r = await get<{ channels: GuideChannel[]; admin: boolean }>('/api/radio/opas');
			channels = r.channels;
			admin = r.admin;
			status = 'ready';
			radiopaja.nowPlaying(r.channels);
		} catch {
			if (status !== 'ready') status = 'error';
		}
	}

	$effect(() => {
		load();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') load();
		}, 30_000);
		return () => clearInterval(timer);
	});

	function ago(sec: number): string {
		return t.radiopaja.ago(Math.floor(sec / 60));
	}

	function since(ts: number): string {
		return ago(Date.now() / 1000 - ts);
	}

	async function add(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (addState === 'sending' || !url.trim()) return;
		addState = 'sending';
		addError = '';
		try {
			const r = await post<{ status: string; exists?: boolean }>('/api/radio/kanavat', { url: url.trim(), name: name.trim() });
			addState = r.exists ? 'exists' : r.status === 'lisatty' ? 'lisatty' : 'odottaa';
			url = '';
			name = '';
			onadded();
			if (r.status === 'lisatty') load();
		} catch (err) {
			addState = err instanceof ApiError && err.status === 429 ? 'toomany' : 'failed';
			if (err instanceof ApiError && err.status === 400) addError = String(err.data?.message ?? '');
		}
	}

	async function search(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (searching || term.trim().length < 2) return;
		searching = true;
		try {
			hits = (await post<{ results: SearchHit[] }>('/api/radio/kanavat/haku', { term: term.trim() })).results;
		} catch {
			hits = [];
		} finally {
			searching = false;
		}
	}

	async function addHit(h: SearchHit): Promise<void> {
		hitState[h.url] = 'sending';
		try {
			const r = await post<{ status: string }>('/api/radio/kanavat', { url: h.url, name: h.name });
			hitState[h.url] = r.status;
			onadded();
			if (r.status === 'lisatty') load();
		} catch (err) {
			hitState[h.url] = err instanceof ApiError && err.status === 429 ? 'toomany' : 'failed';
		}
	}

	async function remove(ch: GuideChannel): Promise<void> {
		if (!confirm(t.radiopaja.confirmRemove(ch.name))) return;
		try {
			await del(`/api/admin/radio/kanavat/${ch.id}`);
			if (radiopaja.channelId === ch.id) radiopaja.stop();
			load();
		} catch {
			/* lista päivittyy seuraavalla kierroksella */
		}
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

<section class="guide" aria-labelledby="ohjelmaopas" data-radio-guide={status}>
	<h2 id="ohjelmaopas">{t.radiopaja.guideTitle}</h2>
	<p class="hint">{t.radiopaja.guideHint}</p>
	{#if status === 'loading'}
		<p class="hint" role="status">{t.app.loading}</p>
	{:else if status === 'error'}
		<p class="notice error">{t.radiopaja.loadFailed}</p>
	{:else if !channels.length}
		<p class="hint">{t.radiopaja.noChannels}</p>
	{:else}
		<ul class="channels">
			{#each channels as ch (ch.id)}
				{@const on = radiopaja.kind === 'live' && radiopaja.channelId === ch.id}
				<li class:on data-radio-channel={ch.id}>
					<div class="head">
						<div class="name">
							<strong>{ch.name}</strong>
							{#if ch.genre}<span class="genre">{ch.genre}</span>{/if}
						</div>
						<div class="actions">
							<button
								type="button"
								class="btn"
								class:quiet={on}
								onclick={() => (on ? radiopaja.toggle() : radiopaja.playLive(ch))}
								data-radio-listen={ch.id}
							>
								<Icon name={on && radiopaja.playing ? 'pause' : 'play'} />{on && radiopaja.playing ? t.radiopaja.listening : t.radiopaja.listen}
							</button>
							{#if admin}
								<button type="button" class="icon-btn" aria-label={t.radiopaja.removeChannel} onclick={() => remove(ch)} data-radio-remove={ch.id}>
									<Icon name="trash" size="1.1em" />
								</button>
							{/if}
						</div>
					</div>
					<div class="now">
						<span class="label">{t.radiopaja.nowPlaying}</span>
						{#if ch.now}
							<span class="song" data-radio-now>{[ch.now.artist, ch.now.title].filter(Boolean).join(' – ')}</span>
							<span class="meta">{ago(ch.now.age)}{ch.now.source === 'shazam' ? ` · ${t.radiopaja.recognized}` : ''}</span>
						{:else}
							<span class="meta">{t.radiopaja.unknown}</span>
						{/if}
					</div>
					{#if ch.history.length}
						<button type="button" class="more" aria-expanded={open === ch.id} onclick={() => (open = open === ch.id ? null : ch.id)}>
							{t.radiopaja.recent} ({ch.history.length})
						</button>
						{#if open === ch.id}
							<ol class="history" data-radio-history>
								{#each ch.history as h (h.started_at + h.title)}
									<li><span>{[h.artist, h.title].filter(Boolean).join(' – ')}</span><span class="meta">{since(h.started_at)}</span></li>
								{/each}
							</ol>
						{/if}
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>

<section class="add" aria-labelledby="lisaa-kanava" data-radio-add-channel>
	<h2 id="lisaa-kanava"><Icon name="plus" />{t.radiopaja.addChannel}</h2>
	<p class="hint">{t.radiopaja.addHint}</p>
	<form class="row" onsubmit={add}>
		<label class="wide">
			<span>{t.radiopaja.channelUrl}</span>
			<input type="url" bind:value={url} maxlength="2000" required placeholder="https://" autocomplete="off" data-radio-url />
		</label>
		<label>
			<span>{t.radiopaja.channelName}</span>
			<input bind:value={name} maxlength="120" autocomplete="off" data-radio-name />
		</label>
		<button class="btn" type="submit" disabled={addState === 'sending'} data-radio-add><Icon name="plus" />{t.radiopaja.add}</button>
	</form>
	<p class="state" class:error={addState === 'failed' || addState === 'toomany'} aria-live="polite" data-radio-add-state={addState}>{addText}</p>

	<form class="row" onsubmit={search}>
		<label class="wide">
			<span>{t.radiopaja.searchLabel}</span>
			<input type="search" bind:value={term} maxlength="120" placeholder={t.radiopaja.searchPlaceholder} autocomplete="off" data-radio-search />
		</label>
		<button class="btn quiet" type="submit" disabled={searching}><Icon name="search" />{searching ? t.radiopaja.searching : t.radiopaja.search}</button>
	</form>
	{#if hits}
		{#if !hits.length}
			<p class="hint">{t.radiopaja.noResults}</p>
		{:else}
			<ul class="hits" data-radio-hits>
				{#each hits as h (h.url)}
					<li>
						<div class="hit-text">
							<strong>{h.name}</strong>
							<span class="meta">{[h.country, h.codec, h.bitrate ? `${h.bitrate} kbps` : null].filter(Boolean).join(' · ')}</span>
							{#if !h.added && !h.approvedHost}<span class="meta warn">{t.radiopaja.needsApproval}</span>{/if}
						</div>
						{#if h.added || hitState[h.url] === 'lisatty'}
							<span class="meta ok">{h.added ? t.radiopaja.alreadyAdded : t.radiopaja.sentAdded}</span>
						{:else if hitState[h.url] === 'odottaa'}
							<span class="meta">{t.radiopaja.statuses.odottaa}</span>
						{:else}
							<button type="button" class="btn quiet" disabled={hitState[h.url] === 'sending'} onclick={() => addHit(h)}>
								<Icon name="plus" />{t.radiopaja.add}
							</button>
							{#if hitState[h.url] === 'failed' || hitState[h.url] === 'toomany'}
								<span class="meta warn">{hitState[h.url] === 'toomany' ? t.radiopaja.tooMany : t.radiopaja.failed}</span>
							{/if}
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
	<RadioRequests rows={requests} kind="kanava" />
</section>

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

	.hint,
	.meta {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.channels {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(20rem, 1fr));
		gap: 0.8rem;
	}

	.channels > li {
		display: grid;
		gap: 0.5rem;
		align-content: start;
		padding: 0.8rem 0.9rem;
		border-radius: 12px;
		border: 1px solid var(--line);
		background: color-mix(in oklab, var(--night-1) 70%, transparent);
	}

	.channels > li.on {
		border-color: var(--sun);
		box-shadow: 0 0 0 1px var(--sun-soft);
	}

	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.6rem;
	}

	.name {
		display: grid;
		min-width: 0;
	}

	.name strong {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.genre {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.actions {
		display: flex;
		align-items: center;
		gap: 0.3rem;
		flex: none;
	}

	.now {
		display: grid;
		gap: 0.1rem;
	}

	.label {
		font-size: 0.72rem;
		font-weight: 700;
		text-transform: uppercase;
		letter-spacing: 0.06em;
		color: var(--sun);
	}

	.song {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.more {
		justify-self: start;
		padding: 0;
		border: 0;
		background: none;
		color: var(--frost);
		font-size: var(--fs-s);
		text-decoration: underline;
		cursor: pointer;
	}

	.history {
		margin: 0;
		padding-left: 1.2rem;
		display: grid;
		gap: 0.25rem;
		font-size: var(--fs-s);
	}

	.history li {
		display: flex;
		justify-content: space-between;
		gap: 0.6rem;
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
		flex: 1 1 12rem;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.row label.wide {
		flex: 2 1 18rem;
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

	.state.error,
	.warn {
		color: var(--lingon);
	}

	.ok {
		color: var(--lichen);
	}

	.hits {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
		max-width: 52rem;
	}

	.hits li {
		display: flex;
		align-items: center;
		gap: 0.8rem;
		padding: 0.45rem 0.7rem;
		border-radius: 10px;
		border: 1px solid var(--line);
	}

	.hit-text {
		flex: 1;
		display: grid;
		min-width: 0;
	}
</style>
