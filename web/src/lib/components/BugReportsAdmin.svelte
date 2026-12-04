<script lang="ts">
	import { onMount } from 'svelte';
	import { get, patch, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import { ti } from '$lib/i18n/idea';
	import type { BugReportList, BugReportRow, BugStatus } from '$lib/types';

	// Ylläpito (beta.12): käyttäjien vikailmoitukset. Vain role-admin, vain selaimessa.

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	const STATUSES: BugStatus[] = ['uusi', 'tutkitaan', 'korjattu', 'ei_korjata'];

	let filter = $state<'avoimet' | 'kaikki'>('avoimet');
	// 0.10.0: vikailmoitukset ja kehitysideat omilla välilehdillään.
	let laji = $state<'vika' | 'idea'>('vika');
	type Valitys = { url: string; title: string; fields: { id: string; value: string }[]; repo: string };
	let valitys = $state<(Valitys & { id: string }) | null>(null);
	let valitysDialog = $state<HTMLDialogElement>();
	let data = $state<BugReportList | null>(null);
	let failed = $state(false);
	let busy = $state<string | null>(null);
	let notes = $state<Record<string, string>>({});

	const openCount = $derived(data ? data.open.vika + data.open.idea : 0);

	async function load(): Promise<void> {
		try {
			data = await get<BugReportList>(`/api/admin/ilmoitukset?tila=${filter}&laji=${laji}`);
			failed = false;
			notes = Object.fromEntries(data.reports.map((r) => [r.id, r.note ?? '']));
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
	});

	async function setStatus(r: BugReportRow, status: BugStatus, withNote = false): Promise<void> {
		busy = r.id;
		try {
			const body: Record<string, unknown> = { status };
			if (withNote) body.note = notes[r.id] ?? '';
			await patch(`/api/admin/ilmoitukset/${r.id}`, body);
			onnotice(t.bug.saved);
			await load();
		} catch {
			onnotice(t.bug.failed);
		} finally {
			busy = null;
		}
	}

	async function copy(r: BugReportRow): Promise<void> {
		const text = JSON.stringify(r, null, 2);
		try {
			await navigator.clipboard.writeText(text);
			onnotice(t.bug.copied);
		} catch {
			/* leikepöytä ei käytettävissä (esim. ilman HTTPS:ää): tiedot näkyvät avattavana */
		}
	}

	async function valmisteleValitys(r: BugReportRow): Promise<void> {
		busy = r.id;
		try {
			const v = await get<Valitys>(`/api/admin/ilmoitukset/${r.id}/kehittajille`);
			valitys = { ...v, id: r.id };
			await Promise.resolve();
			valitysDialog?.showModal();
		} catch {
			onnotice(ti.forwardFailed);
		} finally {
			busy = null;
		}
	}

	async function avaaGithub(): Promise<void> {
		if (!valitys) return;
		window.open(valitys.url, '_blank', 'noopener,noreferrer');
		const id = valitys.id;
		valitysDialog?.close();
		try {
			await post(`/api/admin/ilmoitukset/${id}/kehittajille`);
		} finally {
			await load();
		}
	}

	function when(iso: string): string {
		return new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' });
	}

	function who(r: BugReportRow): string {
		const parts = [r.profileName && r.profileName !== r.accountName ? `${r.profileName} (${r.accountName})` : r.accountName];
		if (r.clientKind === 'laite') parts.push(t.bug.tv);
		return parts.join(', ');
	}

	function hasContext(r: BugReportRow): boolean {
		return Object.keys(r.context ?? {}).length > 0;
	}
</script>

<section aria-labelledby="vikailmoitukset">
	<h2 id="vikailmoitukset">
		{t.bug.adminTitle}
		{#if openCount}<span class="count">{openCount}</span>{/if}
	</h2>
	<div class="filters" role="tablist" aria-label={t.bug.adminTitle}>
		{#each [['vika', ti.tabBugs, data?.open.vika ?? 0], ['idea', ti.tabIdeas, data?.open.idea ?? 0]] as [value, label, n] (value)}
			<button
				type="button"
				class="chip"
				role="tab"
				aria-selected={laji === value}
				data-laji={value}
				onclick={() => {
					laji = value as 'vika' | 'idea';
					load();
				}}>{label}{#if n}&nbsp;·&nbsp;{n}{/if}</button
			>
		{/each}
	</div>
	<p class="muted">{laji === 'idea' ? ti.ideasIntro : t.bug.adminIntro}</p>

	<div class="filters" role="radiogroup" aria-label={t.bug.status}>
		{#each [['avoimet', t.bug.filterOpen], ['kaikki', t.bug.filterAll]] as [value, label] (value)}
			<button
				type="button"
				class="chip"
				role="radio"
				aria-checked={filter === value}
				onclick={() => {
					filter = value as 'avoimet' | 'kaikki';
					load();
				}}>{label}</button
			>
		{/each}
	</div>

	{#if failed}
		<p class="notice error">{t.bug.failed}</p>
	{:else if data && !data.reports.length}
		<p class="muted">{laji === 'idea' ? ti.noneIdeas : t.bug.none}</p>
	{:else if data}
		<ol class="reports">
			{#each data.reports as r (r.id)}
				<li class={`report st-${r.status}`} data-ilmoitus={r.kind}>
					<div class="meta">
						<span class="status">{t.bug.statuses[r.status] ?? r.status}</span>
						{#if r.category}<span class="cat" title={t.bug.category}>{r.kind === 'idea' ? (ti.topics[r.category] ?? r.category) : (t.bug.categories[r.category] ?? r.category)}</span>{/if}
						<time datetime={r.createdAt}>{when(r.createdAt)}</time>
						<span>{who(r)}</span>
						{#if r.page}<code>{r.page}</code>{/if}
						<span class="ver">{r.appVersion}</span>
					</div>
					<p class="message">{r.message}</p>
					{#if r.forwardedAt}<p class="muted forwarded" data-valitetty>{ti.forwarded(when(r.forwardedAt))}</p>{/if}
					{#if r.kind !== 'idea'}
					<details>
						<summary>{t.bug.details}</summary>
						{#if hasContext(r) || r.userAgent}
							<pre>{JSON.stringify({ itemId: r.itemId ?? undefined, userAgent: r.userAgent ?? undefined, ...r.context }, null, 2)}</pre>
						{:else}
							<p class="muted">{t.bug.noDetails}</p>
						{/if}
					</details>
					{/if}
					<label class="field note">
						<span>{t.bug.note}</span>
						<input class="input" bind:value={notes[r.id]} maxlength="2000" autocomplete="off" />
					</label>
					<div class="actions">
						{#each STATUSES as s (s)}
							<button
								type="button"
								class="btn"
								class:primary={s === r.status}
								aria-pressed={s === r.status}
								disabled={busy === r.id}
								onclick={() => setStatus(r, s, true)}>{t.bug.statuses[s]}</button
							>
						{/each}
						<button type="button" class="btn quiet" onclick={() => copy(r)}>{t.bug.copy}</button>
						{#if data.feedback}
							<button type="button" class="btn quiet" disabled={busy === r.id} onclick={() => valmisteleValitys(r)} data-valita>{ti.forward}</button>
						{/if}
					</div>
				</li>
			{/each}
		</ol>
	{/if}
</section>

<dialog bind:this={valitysDialog} class="valitys" aria-labelledby="valitys-otsikko" data-valitys onclose={() => (valitys = null)}>
	{#if valitys}
		<h2 id="valitys-otsikko">{ti.forwardTitle}</h2>
		<p class="muted">{ti.forwardIntro}</p>
		<p class="vtitle"><strong>{valitys.title}</strong></p>
		{#each valitys.fields as f (f.id)}
			<p class="vlabel">{ti.fields[f.id] ?? f.id}</p>
			<pre data-kentta={f.id}>{f.value}</pre>
		{/each}
		<p class="muted small"><code>{valitys.repo}</code></p>
		<div class="actions">
			<button type="button" class="btn quiet" onclick={() => valitysDialog?.close()}>{ti.cancel}</button>
			<button type="button" class="btn primary" onclick={avaaGithub} data-avaa-github>{ti.forwardOpen}</button>
		</div>
	{/if}
</dialog>

<style>
	.valitys {
		width: min(40rem, calc(100vw - 2rem));
		max-height: calc(100dvh - 2rem);
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 1.4rem 1.6rem;
		box-shadow: var(--shadow);
	}

	.valitys::backdrop {
		background: var(--scrim);
	}

	.valitys pre {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 14rem;
		overflow: auto;
		font-size: var(--fs-s);
	}

	.valitys .vtitle {
		margin-top: 1rem;
	}

	.valitys .vlabel {
		margin: 0.8rem 0 0.2rem;
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.valitys .actions {
		display: flex;
		justify-content: flex-end;
		gap: 0.6rem;
		margin-top: 1rem;
	}

	.forwarded {
		margin: 0;
		font-size: var(--fs-s);
	}

	/* Sama osion ulkoasu kuin asetussivun muissa osioissa. */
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

	.filters {
		display: flex;
		gap: 0.5rem;
	}

	.chip {
		border: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		padding: 0.35rem 0.9rem;
		border-radius: 999px;
		cursor: pointer;
	}

	.chip[aria-selected='true'],
	.chip[aria-checked='true'] {
		background: var(--night-3);
		color: var(--snow);
		border-color: var(--frost);
	}

	/* Valmis valinta (beta.13): mistä vianetsintä aloitetaan. */
	.cat {
		padding: 0.1rem 0.55rem;
		border-radius: 999px;
		border: 1px solid color-mix(in oklab, var(--sun) 60%, transparent);
		color: var(--snow);
		font-weight: 600;
	}

	.reports {
		list-style: none;
		display: grid;
		gap: 0.9rem;
		padding: 0;
		margin: 0;
	}

	.report {
		display: grid;
		gap: 0.6rem;
		padding: 1rem 1.1rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-1);
		border-left: 3px solid var(--line);
	}

	.report.st-uusi {
		border-left-color: var(--sun);
	}

	.report.st-tutkitaan {
		border-left-color: var(--frost);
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

	code {
		font-size: var(--fs-xs);
		word-break: break-all;
	}

	.message {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}

	summary {
		cursor: pointer;
		color: var(--frost);
		font-size: var(--fs-s);
		width: fit-content;
	}

	pre {
		max-height: 20rem;
		overflow: auto;
		margin-top: 0.4rem;
		padding: 0.7rem 0.8rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		background: var(--night-0);
		font-size: var(--fs-xs);
		white-space: pre-wrap;
		word-break: break-word;
	}

	.note {
		max-width: 36rem;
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
