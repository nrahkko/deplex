<script lang="ts">
	import { ApiError, del, get, put } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	// Omien kanavien ohjelmaopas (beta.35, päätös 2.11.2026: A). Kanavalle valitaan opaslähde iptv-org:n
	// luettelosta (haku tai ehdotus listan tvg-id:n ja nimen perusteella) tai käsin (sivusto + tunniste).
	// Osoitetta ei anneta: ydin kirjoittaa channels.xml:n ja media-epg hakee oppaan.

	export type Opas = { site: string; siteId: string; nimi: string; lang?: string; ohjelmia: number; viimeisin: string | null } | null;
	type Rivi = { site: string; siteId: string; xmltvId: string; lang: string; nimi: string };
	type Tila = { opas: Opas; ehdotukset: Rivi[]; tvgId: string | null };

	let { ondone }: { ondone?: (kanava: string, opas: Opas, viesti: string) => void } = $props();

	let dialog = $state<HTMLDialogElement>();
	let kanava = $state<{ id: string; nimi: string } | null>(null);
	let tila = $state<Tila | null>(null);
	let haku = $state('');
	let osumat = $state<Rivi[] | null>(null);
	let raja = $state(40);
	let haetaan = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let kasin = $state(false);
	let site = $state('');
	let siteId = $state('');
	let lang = $state('en');
	let ajastin: ReturnType<typeof setTimeout> | undefined;

	export async function open(id: string, nimi: string): Promise<void> {
		kanava = { id, nimi };
		tila = null;
		haku = '';
		osumat = null;
		error = null;
		kasin = false;
		site = siteId = '';
		lang = 'en';
		dialog?.showModal();
		try {
			tila = await get<Tila>(`/api/livetv/omat/kanavat/${id}/opas`);
		} catch (e) {
			error = viesti(e);
		}
	}

	function close(): void {
		if (dialog?.open) dialog.close();
	}

	function viesti(e: unknown): string {
		if (e instanceof ApiError && e.data && typeof e.data.message === 'string') return e.data.message;
		return t.omat.failed;
	}

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	function hae(): void {
		clearTimeout(ajastin);
		const q = haku.trim();
		if (q.length < 2) {
			osumat = null;
			return;
		}
		ajastin = setTimeout(async () => {
			haetaan = true;
			try {
				const r = await get<{ osumat: Rivi[]; raja: number }>(`/api/livetv/omat/opas/haku?q=${encodeURIComponent(q)}`);
				osumat = r.osumat;
				raja = r.raja;
			} catch (e) {
				error = viesti(e);
			} finally {
				haetaan = false;
			}
		}, 250);
	}

	async function valitse(r: { site: string; siteId: string; lang?: string }): Promise<void> {
		if (!kanava) return;
		busy = true;
		error = null;
		try {
			const res = await put<{ opas: Opas }>(`/api/livetv/omat/kanavat/${kanava.id}/opas`, { site: r.site, siteId: r.siteId, lang: r.lang });
			ondone?.(kanava.id, res.opas, t.opas.saved);
			close();
		} catch (e) {
			error = viesti(e);
		} finally {
			busy = false;
		}
	}

	async function poista(): Promise<void> {
		if (!kanava) return;
		busy = true;
		error = null;
		try {
			await del(`/api/livetv/omat/kanavat/${kanava.id}/opas`);
			ondone?.(kanava.id, null, t.opas.removed);
			close();
		} catch (e) {
			error = viesti(e);
		} finally {
			busy = false;
		}
	}
</script>

{#snippet rivi(r: Rivi, merkki: string)}
	<li>
		<span>
			<strong>{r.nimi}</strong>
			<span class="muted small">· {r.site}{r.lang ? ` · ${r.lang}` : ''}{r.xmltvId ? ` · ${r.xmltvId}` : ''}</span>
		</span>
		<button class="btn" type="button" disabled={busy} onclick={() => valitse(r)} data-opas-valitse={merkki}>{t.opas.use}</button>
	</li>
{/snippet}

<dialog bind:this={dialog} aria-labelledby="opas-otsikko" data-opas-valinta={kanava?.id}>
	{#if kanava}
		<header>
			<h2 id="opas-otsikko" class="title-font">{t.opas.title}</h2>
			<button class="btn quiet" type="button" onclick={close} aria-label={t.opas.close}><Icon name="close" /></button>
		</header>
		<p><strong>{kanava.nimi}</strong></p>
		<p class="muted small">{t.opas.intro}</p>
		{#if error}<p class="notice error" role="alert" data-opas-virhe>{error}</p>{/if}
		{#if !tila}
			<p class="muted">…</p>
		{:else}
			{#if tila.opas}
				<div class="nykyinen" data-opas-nykyinen>
					<p>
						{t.opas.current(tila.opas.nimi, tila.opas.site)}<br />
						<span class="muted small">{tila.opas.ohjelmia > 0 ? t.opas.programs(tila.opas.ohjelmia, when(tila.opas.viimeisin)) : tila.opas.viimeisin ? t.opas.noPrograms : t.opas.waiting}</span>
					</p>
					<button class="btn quiet" type="button" disabled={busy} onclick={poista} data-opas-poista>{t.opas.remove}</button>
				</div>
			{:else}
				<p class="muted" data-opas-ei>{t.opas.none}</p>
			{/if}
			{#if tila.ehdotukset.length}
				<h3>{t.opas.suggestions}</h3>
				<ul class="osumat" data-opas-ehdotukset>
					{#each tila.ehdotukset as r (`${r.site}|${r.siteId}`)}{@render rivi(r, `${r.site}|${r.siteId}`)}{/each}
				</ul>
			{/if}
			<label class="field">
				<span>{t.opas.search}</span>
				<input class="input" type="search" bind:value={haku} oninput={hae} placeholder={t.opas.searchHint} autocomplete="off" data-opas-haku />
			</label>
			{#if haetaan}
				<p class="muted small">{t.opas.searching}…</p>
			{:else if osumat}
				{#if osumat.length === 0}
					<p class="muted small" data-opas-ei-osumia>{t.opas.noResults}</p>
				{:else}
					<ul class="osumat" data-opas-osumat>
						{#each osumat as r (`${r.site}|${r.siteId}`)}{@render rivi(r, `${r.site}|${r.siteId}`)}{/each}
					</ul>
					{#if osumat.length >= raja}<p class="muted small">{t.opas.capped(raja)}</p>{/if}
				{/if}
			{/if}
			<button class="btn quiet" type="button" aria-expanded={kasin} onclick={() => (kasin = !kasin)} data-opas-kasin>{t.opas.manual}</button>
			{#if kasin}
				<form
					class="kasin"
					onsubmit={(e) => {
						e.preventDefault();
						valitse({ site: site.trim().toLowerCase(), siteId: siteId.trim(), lang: lang.trim().toLowerCase() });
					}}
				>
					<p class="muted small">{t.opas.manualHint}</p>
					<label class="field"><span>{t.opas.site}</span><input class="input" bind:value={site} maxlength="80" required placeholder="pluto.tv" data-opas-site /></label>
					<label class="field"><span>{t.opas.siteId}</span><input class="input" bind:value={siteId} maxlength="200" required data-opas-site-id /></label>
					<label class="field"><span>{t.opas.lang}</span><input class="input" bind:value={lang} maxlength="3" required pattern={'[a-z]{2,3}'} data-opas-lang /></label>
					<button class="btn primary" type="submit" disabled={busy} data-opas-tallenna>{t.opas.save}</button>
				</form>
			{/if}
		{/if}
	{/if}
</dialog>

<style>
	dialog {
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 1.4rem 1.6rem;
		box-shadow: var(--shadow);
		width: min(40rem, calc(100vw - 2rem));
		max-height: calc(100vh - 2rem);
		overflow: auto;
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}

	header {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
	}

	h2 {
		font-size: var(--fs-l);
		margin: 0;
	}

	h3 {
		font-size: var(--fs-m);
		margin: 0.8rem 0 0.3rem;
	}

	p {
		margin: 0.4rem 0;
	}

	.small {
		font-size: var(--fs-s);
	}

	.nykyinen {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		flex-wrap: wrap;
		padding: 0.6rem 0.8rem;
		border: 1px solid var(--line);
		border-radius: 10px;
	}

	.osumat {
		list-style: none;
		padding: 0;
		margin: 0 0 0.8rem;
		display: grid;
		gap: 0.4rem;
	}

	.osumat li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 0.8rem;
	}

	.field {
		margin-top: 0.6rem;
	}

	.kasin {
		display: grid;
		gap: 0.5rem;
		margin-top: 0.6rem;
	}
</style>
