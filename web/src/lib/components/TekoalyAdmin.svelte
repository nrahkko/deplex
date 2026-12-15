<script lang="ts">
	// 0.38.0: tekoäly ylläpidossa. Ei asennettu → mitä se tekee ja komento lisäämiseen. Asennettu → tila, merkityshaku
	// päälle/pois, hakemiston päivitys ja komento poistamiseen. Deplex ei voi itse lisätä tai poistaa kontteja.
	import { onDestroy, onMount } from 'svelte';
	import { get, post, put } from '$lib/api';
	import { dateLocale } from '$lib/i18n';
	import { ts } from '$lib/i18n/setup';
	import { session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';

	type Komento = { method: 'sh' | 'ps1'; command: string };
	type Tila = {
		installed: boolean;
		add?: Komento[];
		remove?: Komento[];
		bundled?: boolean;
		local?: boolean;
		model?: string;
		reachable?: boolean;
		search?: boolean;
		profilesOff?: number;
		modelError?: string | null;
		retry?: Komento[];
		index?: { items: number; done: number; running: boolean; builtAt: string | null; error: string | null };
	};

	const k = $derived(ts.ai);
	const u = $derived(ts.upd);
	const OHJE = 'https://github.com/nrahkko/deplex/blob/main/docs/ai.md';

	let tila = $state<Tila | null>(null);
	let virhe = $state('');
	let ilmoitus = $state('');
	let kesken = $state(false);
	let kopioitu = $state('');
	let ajastin: ReturnType<typeof setTimeout> | undefined;

	async function lataa(): Promise<void> {
		try {
			tila = await get<Tila>('/api/admin/tekoaly');
			virhe = '';
		} catch {
			virhe = k.loadFailed;
		}
		clearTimeout(ajastin);
		// Hakemisto rakentuu taustalla: tila päivittyy, kunnes se on valmis.
		if (tila?.installed && (tila.index?.running || !tila.reachable || (tila.index && tila.index.done < tila.index.items))) {
			ajastin = setTimeout(lataa, 3000);
		}
	}

	async function asetaHaku(haku: boolean): Promise<void> {
		kesken = true;
		virhe = '';
		try {
			await put('/api/admin/tekoaly', { haku });
			session.set(await get<Me>('/api/me'));
			await lataa();
		} catch {
			virhe = k.saveFailed;
		} finally {
			kesken = false;
		}
	}

	async function rakenna(): Promise<void> {
		try {
			await post('/api/admin/tekoaly/rakenna', {});
			ilmoitus = k.rebuildStarted;
			setTimeout(lataa, 1200);
		} catch {
			virhe = k.saveFailed;
		}
	}

	async function kopioi(c: Komento): Promise<void> {
		try {
			await navigator.clipboard.writeText(c.command);
			kopioitu = c.command;
		} catch {
			/* valitse teksti käsin */
		}
	}

	function aika(s: string | null | undefined): string {
		return s ? new Date(s).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	onMount(lataa);
	onDestroy(() => clearTimeout(ajastin));
</script>

{#snippet komennot(lista: Komento[], otsikko: string, compose: string)}
	<p>{otsikko}</p>
	{#each lista as c (c.method)}
		<div class="komento" data-method={c.method}>
			<div class="otsake">
				<span>{u.methods[c.method]}</span>
				<button class="btn small" type="button" onclick={() => kopioi(c)}>{kopioitu === c.command ? k.copied : k.copy}</button>
			</div>
			<pre><code>{c.command}</code></pre>
		</div>
	{/each}
	<p class="muted small">{compose}</p>
{/snippet}

<section aria-labelledby="ai-otsikko" class="tekoaly" data-testid="tekoaly-admin">
	<h2 id="ai-otsikko">{k.title}</h2>
	<p class="muted">{k.lead}</p>

	{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}
	{#if ilmoitus}<p class="muted small" role="status">{ilmoitus}</p>{/if}

	{#if tila && !tila.installed}
		<p data-ai-tila="ei"><strong>{k.notInstalled}</strong> {k.neverAuto}</p>
		<h3>{k.addTitle}</h3>
		<p class="muted small">{k.addWhat}</p>
		{@render komennot(tila.add ?? [], k.addCommand, k.addCompose)}
		<p class="small"><a href={OHJE} target="_blank" rel="noopener noreferrer">{k.guide}</a></p>
	{:else if tila}
		<p data-ai-tila="kylla"><strong>{k.installed}</strong></p>
		{#if tila.modelError}
			<div class="mallivirhe" role="alert" data-ai-mallivirhe>
				<p><strong>{k.modelErrorTitle}</strong></p>
				<p class="small"><code>{tila.modelError}</code></p>
				<p class="small">{k.modelErrorHelp}</p>
				{@render komennot(tila.retry ?? [], k.addCommand, k.addCompose)}
			</div>
		{/if}
		<dl class="tiedot">
			<dt>{tila.bundled ? k.bundled : k.external}</dt>
			<dd class:ok={tila.reachable} class:pois={!tila.reachable} data-ai-vastaa={tila.reachable ? '1' : '0'}>
				{tila.reachable ? k.reachable : k.unreachable}
			</dd>
			<dt>{k.model}</dt>
			<dd>{tila.model}</dd>
			<dt>{k.index}</dt>
			<dd data-ai-hakemisto>
				{tila.index ? k.indexState(tila.index.done, tila.index.items) : '–'}{#if tila.index?.running} · {k.indexing}{/if}
				{#if tila.index?.error}<br /><span class="virhe small">{tila.index.error}</span>{/if}
			</dd>
			<dt>{k.builtAt}</dt>
			<dd>{aika(tila.index?.builtAt)}</dd>
		</dl>

		<label class="valinta">
			<input type="checkbox" checked={tila.search} disabled={kesken} onchange={(e) => asetaHaku(e.currentTarget.checked)} data-ai-haku />
			<span>{k.searchOn}</span>
		</label>
		<p class="muted small">{k.searchNote}{#if tila.profilesOff} {k.profilesOff(tila.profilesOff)}{/if}</p>
		<p><button type="button" class="btn" disabled={!tila.search || tila.index?.running} onclick={rakenna} data-ai-rakenna>{k.rebuild}</button></p>

		<h3>{k.removeTitle}</h3>
		<p class="muted small">{k.removeWhat}</p>
		{@render komennot(tila.remove ?? [], k.removeCommand, k.removeCompose)}
		<p class="small"><a href={OHJE} target="_blank" rel="noopener noreferrer">{k.guide}</a></p>
	{/if}
</section>

<style>
	.tekoaly {
		display: grid;
		gap: 0.8rem;
		min-width: 0;
	}

	h3 {
		margin-top: 0.8rem;
		font-size: var(--fs-l);
	}

	.tiedot {
		display: grid;
		grid-template-columns: max-content 1fr;
		gap: 0.35rem 1rem;
		margin: 0;
	}

	.tiedot dt {
		color: var(--frost);
	}

	.tiedot dd {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	.ok {
		color: var(--lichen);
	}

	.pois,
	.virhe {
		color: var(--lingon);
	}

	.mallivirhe {
		padding: 0.8rem 1rem;
		border: 1px solid var(--lingon);
		border-radius: 12px;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	.mallivirhe p {
		margin: 0 0 0.4rem;
	}

	.valinta {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		cursor: pointer;
	}

	.komento {
		margin: 0.4rem 0;
		min-width: 0;
	}

	.komento .otsake {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 0.5rem;
		font-size: 0.85rem;
	}

	.komento pre {
		margin: 0.3rem 0 0;
		padding: 0.6rem 0.7rem;
		border-radius: 8px;
		overflow-x: auto;
		background: color-mix(in srgb, currentColor 8%, transparent);
		white-space: pre-wrap;
		word-break: break-all;
		user-select: all;
	}

	@media (max-width: 560px) {
		.tiedot {
			grid-template-columns: 1fr;
		}

		.tiedot dd {
			margin-bottom: 0.4rem;
		}
	}
</style>
