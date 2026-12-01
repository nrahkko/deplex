<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import type { AdminWishList, AdminWishRow } from '$lib/types';
	import Icon from './Icon.svelte';

	// Ylläpito (beta.19, päätös 31.10.2026): profiilien toiveet. Tarkastele avaa toiveen Seerrissä,
	// Hyväksy vie sen Seerrin kautta lataukseen ja Hylkää kirjaa syyn, jonka toivoja näkee Mediassa.
	// Vain role-admin, vain selaimessa.

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	const FILTERS = ['odottaa', 'hyvaksytty', 'hylatty', 'kirjastossa', 'kaikki'] as const;
	type Filter = (typeof FILTERS)[number];

	let filter = $state<Filter>('odottaa');
	let data = $state<AdminWishList | null>(null);
	let failed = $state(false);
	let busy = $state<string | null>(null);
	/** Hylkäyslomake auki tälle toiveelle. */
	let declining = $state<string | null>(null);
	let reason = $state('');

	const waiting = $derived(data?.counts.odottaa ?? 0);

	async function load(): Promise<void> {
		try {
			data = await get<AdminWishList>(`/api/admin/toiveet?tila=${filter}`);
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

	async function approve(w: AdminWishRow): Promise<void> {
		busy = w.id;
		try {
			await post(`/api/admin/toiveet/${w.id}/hyvaksy`, {});
			onnotice(t.wishes.approved);
		} catch (e) {
			onnotice(errorText(e));
		} finally {
			busy = null;
			await load();
		}
	}

	function openDecline(w: AdminWishRow): void {
		declining = w.id;
		reason = '';
	}

	async function decline(w: AdminWishRow): Promise<void> {
		busy = w.id;
		try {
			await post(`/api/admin/toiveet/${w.id}/hylkaa`, { reason: reason.trim() || null });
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

	function who(w: AdminWishRow): string {
		return w.profileName && w.profileName !== w.accountName ? `${w.profileName} (${w.accountName})` : w.accountName;
	}
</script>

<section aria-labelledby="toiveet-yllapito" data-wishes-admin>
	<h2 id="toiveet-yllapito">
		{t.wishes.adminTitle}
		{#if waiting}<span class="count" data-wishes-waiting>{waiting}</span>{/if}
	</h2>
	<p class="muted">{t.wishes.adminIntro}</p>
	{#if data && !data.enabled}<p class="notice">{t.wishes.disabled}</p>{/if}

	<div class="filters" role="radiogroup" aria-label={t.wishes.adminTitle}>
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
				>{t.wishes.filters[value]}{#if value !== 'kaikki' && data?.counts[value]}<span class="n">{data.counts[value]}</span>{/if}</button
			>
		{/each}
	</div>

	{#if failed}
		<p class="notice error">{t.wishes.failed}</p>
	{:else if data && !data.wishes.length}
		<p class="muted">{t.wishes.none}</p>
	{:else if data}
		<ol class="wishes">
			{#each data.wishes as w (w.id)}
				<li class={`wish st-${w.status}`} data-wish-row={w.id}>
					<div class="cover">
						{#if w.poster}
							<img src={w.poster} alt="" loading="lazy" />
						{:else}
							<Icon name={w.type === 'series' ? 'series' : 'film'} size="1.8em" />
						{/if}
					</div>
					<div class="body">
						<div class="meta">
							<span class="status">{t.wishes.statuses[w.status] ?? w.status}</span>
							<time datetime={w.createdAt}>{when(w.createdAt)}</time>
							<span>{who(w)}</span>
						</div>
						<h3>
							{w.title}
							<span class="sub">{w.type === 'series' ? t.wishes.series : t.wishes.movie}{w.year ? ` · ${w.year}` : ''}</span>
						</h3>
						{#if w.status !== 'odottaa' && w.decidedAt}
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
									{#each t.wishes.reasons as r (r)}
										<button type="button" class="chip" aria-pressed={reason === r} onclick={() => (reason = r)}>{r}</button>
									{/each}
								</div>
								<label class="field">
									<span>{t.wishes.reason}</span>
									<textarea
										class="input"
										bind:value={reason}
										maxlength="500"
										rows="2"
										placeholder={t.wishes.reasonPlaceholder}
										data-decline-reason
									></textarea>
								</label>
								<div class="actions">
									<button type="submit" class="btn danger" disabled={busy === w.id} data-decline-confirm>{t.wishes.declineConfirm}</button>
									<button type="button" class="btn quiet" onclick={() => (declining = null)}>{t.wishes.cancel}</button>
								</div>
							</form>
						{:else}
							<div class="actions">
								{#if w.seerrUrl}
									<a class="btn quiet" href={w.seerrUrl} target="_blank" rel="noopener noreferrer" data-wish-view>{t.wishes.view}<Icon name="ulos" /></a>
								{/if}
								{#if w.status === 'kirjastossa' && w.itemId}
									<a class="btn quiet" href={`/kohde/${w.itemId}`}>{t.wishes.openInMedia}</a>
								{/if}
								{#if w.status === 'odottaa' && data.enabled}
									<button type="button" class="btn primary" disabled={busy === w.id} onclick={() => approve(w)} data-wish-approve>
										<Icon name="check" />{t.wishes.approve}
									</button>
									<button type="button" class="btn danger" disabled={busy === w.id} onclick={() => openDecline(w)} data-wish-decline>
										{t.wishes.decline}
									</button>
								{/if}
							</div>
						{/if}
					</div>
				</li>
			{/each}
		</ol>
	{/if}
</section>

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

	.wish.st-odottaa {
		border-left-color: var(--sun);
	}

	.wish.st-hylatty {
		border-left-color: var(--lingon);
	}

	.wish.st-kirjastossa {
		border-left-color: var(--lichen);
	}

	.cover {
		aspect-ratio: 2 / 3;
		border-radius: 6px;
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
