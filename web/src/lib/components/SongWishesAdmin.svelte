<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import type { SongWishRow } from '$lib/types';
	import Icon from './Icon.svelte';

	// 1.8 (päätös 5.12.2026, P-RADIO3 = B): kappaletoiveet Radiopajaan. Toive odottaa ensin radiota; nettihaku vaatii
	// ylläpitäjän luvan (Salli nettihaku). Hylkäys poistaa toiveen Radiopajasta ja näyttää syyn toivojalle.

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	const FILTERS = ['luvatta', 'radiossa', 'kirjastossa', 'hylatty', 'ei_loytynyt', 'kaikki'] as const;
	type Filter = (typeof FILTERS)[number];
	interface SongList {
		wishes: SongWishRow[];
		counts: Record<string, number>;
		enabled: boolean;
	}

	let filter = $state<Filter>('luvatta');
	let data = $state<SongList | null>(null);
	let failed = $state(false);
	let busy = $state<string | null>(null);
	let declining = $state<string | null>(null);
	let reason = $state('');

	const waiting = $derived(data?.counts.luvatta ?? 0);

	async function load(): Promise<void> {
		try {
			data = await get<SongList>(`/api/admin/radiotoiveet?tila=${filter}`);
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
	});

	function errorText(e: unknown): string {
		return e instanceof ApiError && e.status === 409 ? t.wishes.already : t.wishes.actionFailed;
	}

	async function allow(w: SongWishRow): Promise<void> {
		busy = w.id;
		try {
			await post(`/api/admin/radiotoiveet/${w.id}/salli`, {});
			onnotice(t.songs.allowed);
		} catch (e) {
			onnotice(errorText(e));
		} finally {
			busy = null;
			await load();
		}
	}

	async function decline(w: SongWishRow): Promise<void> {
		busy = w.id;
		try {
			await post(`/api/admin/radiotoiveet/${w.id}/hylkaa`, { reason: reason.trim() || null });
			onnotice(t.wishes.declined);
			declining = null;
		} catch (e) {
			onnotice(errorText(e));
		} finally {
			busy = null;
			await load();
		}
	}

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '';
	}

	function who(w: SongWishRow): string {
		const account = w.accountName ?? '';
		return w.profileName && w.profileName !== account ? `${w.profileName} (${account})` : account;
	}
</script>

{#if data?.enabled !== false}
	<section aria-labelledby="kappaletoiveet-yllapito" data-songs-admin>
		<h2 id="kappaletoiveet-yllapito">
			{t.songs.adminTitle}
			{#if waiting}<span class="count" data-songs-waiting>{waiting}</span>{/if}
		</h2>
		<p class="muted">{t.songs.adminIntro}</p>

		<div class="filters" role="radiogroup" aria-label={t.songs.adminTitle}>
			{#each FILTERS as value (value)}
				<button
					type="button"
					class="chip"
					role="radio"
					aria-checked={filter === value}
					onclick={() => {
						filter = value;
						declining = null;
						load();
					}}
					>{t.songs.filters[value]}{#if value !== 'kaikki' && data?.counts[value]}<span class="n">{data.counts[value]}</span>{/if}</button
				>
			{/each}
		</div>

		{#if failed}
			<p class="notice error">{t.wishes.failed}</p>
		{:else if data && !data.wishes.length}
			<p class="muted">{t.songs.none}</p>
		{:else if data}
			<ol class="wishes">
				{#each data.wishes as w (w.id)}
					<li class={`wish st-${w.status}`} data-song-row={w.id}>
						<div class="cover"><Icon name="musiikki" size="1.8em" /></div>
						<div class="body">
							<div class="meta">
								<span class="status">{w.status === 'radiossa' && w.phase ? w.phase : (t.songs.statuses[w.status] ?? w.status)}</span>
								<time datetime={w.createdAt}>{when(w.createdAt)}</time>
								<span>{who(w)}</span>
								<span>{w.lupa ? t.songs.hasPermission : t.songs.noPermission}</span>
							</div>
							<h3>{w.title}</h3>
							{#if w.lupa && w.decidedAt}
								<p class="decided">{w.decidedBy ? t.wishes.decided(w.decidedBy, when(w.decidedAt)) : t.wishes.auto}</p>
							{/if}
							{#if w.reason}<p class="reason">{t.wishes.reasonLabel(w.reason)}</p>{/if}

							{#if declining === w.id}
								<form
									class="decline"
									onsubmit={(e) => {
										e.preventDefault();
										decline(w);
									}}
								>
									<div class="reasons" role="group" aria-label={t.wishes.reason}>
										{#each t.songs.reasons as r (r)}
											<button type="button" class="chip" aria-pressed={reason === r} onclick={() => (reason = r)}>{r}</button>
										{/each}
									</div>
									<label class="field">
										<span>{t.wishes.reason}</span>
										<textarea class="input" bind:value={reason} maxlength="500" rows="2" placeholder={t.wishes.reasonPlaceholder}></textarea>
									</label>
									<div class="actions">
										<button type="submit" class="btn danger" disabled={busy === w.id} data-song-decline-confirm>{t.wishes.declineConfirm}</button>
										<button type="button" class="btn quiet" onclick={() => (declining = null)}>{t.wishes.cancel}</button>
									</div>
								</form>
							{:else}
								<div class="actions">
									{#if w.status === 'kirjastossa' && w.itemId}
										<a class="btn quiet" href={`/albumi/${w.itemId}`}>{t.songs.listen}</a>
									{/if}
									{#if w.status === 'radiossa' && !w.lupa}
										<button type="button" class="btn primary" disabled={busy === w.id} onclick={() => allow(w)} data-song-allow>
											<Icon name="check" />{t.songs.allow}
										</button>
									{/if}
									{#if w.status === 'radiossa'}
										<button
											type="button"
											class="btn danger"
											disabled={busy === w.id}
											onclick={() => {
												declining = w.id;
												reason = '';
											}}
											data-song-decline>{t.wishes.decline}</button
										>
									{/if}
								</div>
							{/if}
						</div>
					</li>
				{/each}
			</ol>
		{/if}
	</section>
{/if}

<style>
	/* Sama osion ulkoasu kuin vikailmoituksissa. */
	section {
		display: grid;
		gap: 1.2rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
		display: flex;
		align-items: center;
		gap: 0.6rem;
	}

	.count {
		display: inline-grid;
		place-items: center;
		min-width: 1.6rem;
		height: 1.6rem;
		padding: 0 0.45rem;
		border-radius: 999px;
		background: var(--sun);
		color: var(--sun-ink);
		font-size: var(--fs-s);
		font-weight: 700;
	}

	.filters,
	.reasons {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}

	.chip {
		border: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		padding: 0.35rem 0.9rem;
		border-radius: 999px;
		cursor: pointer;
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
	}

	.chip[aria-checked='true'],
	.chip[aria-pressed='true'] {
		background: var(--night-3);
		color: var(--snow);
		border-color: var(--frost);
	}

	.n {
		font-size: var(--fs-xs);
		color: var(--snow);
		font-weight: 650;
	}

	.wishes {
		list-style: none;
		display: grid;
		gap: 0.9rem;
		padding: 0;
		margin: 0;
	}

	.wish {
		display: grid;
		grid-template-columns: 4.6rem 1fr;
		gap: 1rem;
		padding: 0.9rem 1rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-1);
		border-left: 3px solid var(--line);
	}

	.wish.st-radiossa {
		border-left-color: var(--sun);
	}

	.wish.st-hylatty,
	.wish.st-ei_loytynyt {
		border-left-color: var(--lingon);
	}

	.wish.st-kirjastossa {
		border-left-color: var(--lichen);
	}

	.cover {
		aspect-ratio: 1;
		border-radius: 6px;
		overflow: hidden;
		background: var(--night-2);
		display: grid;
		place-items: center;
		color: var(--mist);
	}

	.body {
		display: grid;
		gap: 0.45rem;
		min-width: 0;
		align-content: start;
	}

	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 0.35rem 0.9rem;
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.status {
		font-weight: 650;
		color: var(--snow);
	}

	h3 {
		font-size: var(--fs-m);
		line-height: 1.3;
	}

	.sub {
		font-weight: 400;
		color: var(--frost);
		font-size: var(--fs-s);
		margin-left: 0.4rem;
	}

	.decided,
	.reason {
		font-size: var(--fs-s);
		color: var(--frost);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}

	.decline {
		display: grid;
		gap: 0.7rem;
		max-width: 40rem;
	}

	textarea {
		resize: vertical;
		font: inherit;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.45rem;
	}

	.actions .btn {
		min-height: 2.4rem;
		padding: 0.35rem 0.85rem;
		font-size: var(--fs-s);
	}
</style>
