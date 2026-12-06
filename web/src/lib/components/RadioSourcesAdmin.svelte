<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import type { RadioSourceRow } from '$lib/types';
	import Icon from './Icon.svelte';

	// 1.9 (päätös 6.12.2026, P-RADIO9 = A): aikuiset lisäävät kanavia ja podcasteja; uusi palvelin vaatii ylläpitäjän
	// hyväksynnän. Hyväksyntä sallii palvelimen ja vie kaikki sen odottavat pyynnöt Radiopajaan.

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	const FILTERS = ['odottaa', 'lisatty', 'hylatty', 'virhe', 'kaikki'] as const;
	type Filter = (typeof FILTERS)[number];
	interface SourceList {
		sources: RadioSourceRow[];
		counts: Record<string, number>;
		hosts: string[];
		enabled: boolean;
	}

	let filter = $state<Filter>('odottaa');
	let data = $state<SourceList | null>(null);
	let failed = $state(false);
	let busy = $state<string | null>(null);
	let declining = $state<string | null>(null);
	let reason = $state('');

	const waiting = $derived(data?.counts.odottaa ?? 0);

	async function load(): Promise<void> {
		try {
			data = await get<SourceList>(`/api/admin/radiolahteet?tila=${filter}`);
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

	async function approve(s: RadioSourceRow): Promise<void> {
		busy = s.id;
		try {
			const r = await post<{ status: string; added: number; reason: string | null }>(`/api/admin/radiolahteet/${s.id}/hyvaksy`, {});
			onnotice(r.status === 'virhe' && r.reason ? t.wishes.reasonLabel(r.reason) : t.radiopaja.approved(r.added));
		} catch (e) {
			onnotice(errorText(e));
		} finally {
			busy = null;
			await load();
		}
	}

	async function decline(s: RadioSourceRow): Promise<void> {
		busy = s.id;
		try {
			await post(`/api/admin/radiolahteet/${s.id}/hylkaa`, { reason: reason.trim() || null });
			onnotice(t.radiopaja.declined);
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

	function who(s: RadioSourceRow): string {
		const account = s.accountName ?? '';
		return s.profileName && s.profileName !== account ? `${s.profileName} (${account})` : account;
	}
</script>

{#if data?.enabled !== false}
	<section aria-labelledby="radiolahteet-yllapito" data-radio-sources-admin>
		<h2 id="radiolahteet-yllapito">
			{t.radiopaja.adminTitle}
			{#if waiting}<span class="count" data-radio-sources-waiting>{waiting}</span>{/if}
		</h2>
		<p class="muted">{t.radiopaja.adminIntro}</p>
		{#if data?.hosts.length}<p class="muted">{t.radiopaja.hosts(data.hosts.length)}</p>{/if}

		<div class="filters" role="radiogroup" aria-label={t.radiopaja.adminTitle}>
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
					>{t.radiopaja.filters[value]}{#if value !== 'kaikki' && data?.counts[value]}<span class="n">{data.counts[value]}</span>{/if}</button
				>
			{/each}
		</div>

		{#if failed}
			<p class="notice error">{t.wishes.failed}</p>
		{:else if data && !data.sources.length}
			<p class="muted">{t.radiopaja.none}</p>
		{:else if data}
			<ol class="wishes">
				{#each data.sources as s (s.id)}
					<li class={`wish st-${s.status}`} data-radio-source-row={s.id}>
						<div class="cover"><Icon name={s.kind === 'kanava' ? 'live' : 'audio'} size="1.8em" /></div>
						<div class="body">
							<div class="meta">
								<span class="status">{t.radiopaja.statuses[s.status] ?? s.status}</span>
								<span>{t.radiopaja.kinds[s.kind] ?? s.kind}</span>
								<time datetime={s.createdAt}>{when(s.createdAt)}</time>
								<span>{who(s)}</span>
							</div>
							<h3>{s.name || s.host}</h3>
							<p class="decided url">{s.url}</p>
							{#if s.decidedAt && s.status !== 'odottaa'}
								<p class="decided">{s.decidedBy ? t.wishes.decided(s.decidedBy, when(s.decidedAt)) : t.wishes.auto}</p>
							{/if}
							{#if s.reason}<p class="reason">{t.wishes.reasonLabel(s.reason)}</p>{/if}

							{#if declining === s.id}
								<form
									class="decline"
									onsubmit={(e) => {
										e.preventDefault();
										decline(s);
									}}
								>
									<div class="reasons" role="group" aria-label={t.wishes.reason}>
										{#each t.radiopaja.reasons as r (r)}
											<button type="button" class="chip" aria-pressed={reason === r} onclick={() => (reason = r)}>{r}</button>
										{/each}
									</div>
									<label class="field">
										<span>{t.wishes.reason}</span>
										<textarea class="input" bind:value={reason} maxlength="500" rows="2" placeholder={t.wishes.reasonPlaceholder}></textarea>
									</label>
									<div class="actions">
										<button type="submit" class="btn danger" disabled={busy === s.id} data-radio-source-decline-confirm>{t.wishes.declineConfirm}</button>
										<button type="button" class="btn quiet" onclick={() => (declining = null)}>{t.wishes.cancel}</button>
									</div>
								</form>
							{:else if s.status === 'odottaa'}
								<div class="actions">
									<button type="button" class="btn primary" disabled={busy === s.id} onclick={() => approve(s)} data-radio-source-approve>
										<Icon name="check" />{t.radiopaja.approve} ({s.host})
									</button>
									<button
										type="button"
										class="btn danger"
										disabled={busy === s.id}
										onclick={() => {
											declining = s.id;
											reason = '';
										}}
										data-radio-source-decline>{t.radiopaja.decline}</button
									>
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
	/* Sama osion ulkoasu kuin kappaletoiveissa. */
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

	.url {
		overflow-wrap: anywhere;
	}
</style>
