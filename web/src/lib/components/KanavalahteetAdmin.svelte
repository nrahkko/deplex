<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// Kanavalähteet (beta.27): perheenjäsenten omien kanavien lähetyspalvelimet. Lähetys kulkee
	// kodin palvelimen kautta, joten ylläpitäjä hyväksyy uuden palvelimen. Matrix-ilmoitus linkittää
	// tänne (#kanavalahteet).

	type Palvelin = {
		palvelin: string;
		tila: 'odottaa' | 'hyvaksytty' | 'hylatty';
		pyydetty: string | null;
		kasitelty: string | null;
		syy: string | null;
		pyytaja: string | null;
		kasittelija: string | null;
		kanavia: number;
		/** beta.31: yksityisiksi merkityt (nimet ja listat eivät näy ylläpitäjälle). */
		yksityisia?: number;
		esimerkit: string[];
		listat: string[];
		/** beta.34: listan palvelin, jonka kanavat ohjaavat tänne tai hakevat palat täältä. */
		liittyy?: string | null;
	};

	// beta.35: omille kanaville valitut ohjelmaoppaat ja media-epg:n haun tila.
	type OpasValinta = { tili: string; kanava: string; numero: number; site: string; siteId: string; nimi: string; lang: string; ohjelmia: number; viimeisin: string | null; valittu: string };
	type Oppaat = {
		enabled: boolean;
		hakemisto?: { kanavia: number; sivustoja: number; versio: string } | null;
		channelsKanavia?: number;
		haettu?: string | null;
		ikaTunteina?: number | null;
		ohjelmia?: number | null;
		virhe?: string | null;
		valinnat?: OpasValinta[];
	};

	// beta.37: jaetut kanavat (omistaja ehdottaa, ylläpitäjä hyväksyy).
	type Jako = {
		id: string;
		nimi: string;
		omistaja: string;
		palvelin: string;
		palvelinTila: string;
		toimii: boolean | null;
		tila: 'odottaa' | 'jaettu' | 'hylatty';
		numero: number | null;
		omaNumero: number;
		pyydetty: string | null;
		kasitelty: string | null;
		kasittelija: string | null;
		syy: string | null;
	};
	type Jaot = { kanavat: Jako[]; odottaa: number; numerot: { alku: number; loppu: number } };

	let { onnotice }: { onnotice?: (text: string) => void } = $props();
	let data = $state<{ palvelimet: Palvelin[]; odottaa: number; oppaat?: Oppaat; jaot?: Jaot } | null>(null);
	let jakoHylkays = $state<string | null>(null);
	let jakoSyy = $state('');

	async function paataJako(j: Jako, hyvaksy: boolean): Promise<void> {
		busy = `jako-${j.id}`;
		try {
			await post(`/api/admin/kanavalahteet/jaot/${j.id}/${hyvaksy ? 'hyvaksy' : 'hylkaa'}`, hyvaksy ? {} : { syy: jakoSyy.trim() || null });
			onnotice?.(hyvaksy ? t.kanavalahteet.shareApproved : t.kanavalahteet.shareRejected);
			jakoHylkays = null;
			jakoSyy = '';
			await load();
		} catch {
			onnotice?.(t.kanavalahteet.failed);
		} finally {
			busy = null;
		}
	}
	let failed = $state(false);
	let busy = $state<string | null>(null);
	let hylkays = $state<string | null>(null);
	let syy = $state('');
	let kaikki = $state(false);

	async function load(): Promise<void> {
		try {
			data = await get('/api/admin/kanavalahteet');
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
	});

	async function paata(p: Palvelin, tila: 'hyvaksy' | 'hylkaa'): Promise<void> {
		busy = p.palvelin;
		try {
			await post(`/api/admin/kanavalahteet/${encodeURIComponent(p.palvelin)}/${tila}`, tila === 'hylkaa' ? { syy: syy.trim() || null } : {});
			onnotice?.(tila === 'hyvaksy' ? t.kanavalahteet.approved : t.kanavalahteet.rejectedDone);
			hylkays = null;
			syy = '';
			await load();
		} catch {
			onnotice?.(t.kanavalahteet.failed);
		} finally {
			busy = null;
		}
	}

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	const odottavat = $derived(data?.palvelimet.filter((p) => p.tila === 'odottaa') ?? []);
	const kasitellyt = $derived(data?.palvelimet.filter((p) => p.tila !== 'odottaa') ?? []);
</script>

{#snippet kortti(p: Palvelin)}
	<li data-lahde-palvelin={p.palvelin}>
		<p>
			<strong>{p.palvelin}</strong>
			<span class="muted"> · {t.kanavalahteet.state[p.tila]}</span><br />
			<span class="muted small">
				{t.kanavalahteet.requester(p.pyytaja ?? '–')} · {when(p.pyydetty)}
				{#if p.liittyy && !p.kanavia}<br /><span data-lahde-liittyy>{t.kanavalahteet.related(p.liittyy)}</span>{:else}· {t.kanavalahteet.channels(p.kanavia)}{/if}
				{#if p.esimerkit.length}: {p.esimerkit.join(', ')}{/if}
				{#if p.yksityisia}({t.kanavalahteet.privateCount(p.yksityisia)}){/if}
			</span>
			{#if p.listat.length}
				<br /><span class="muted small">{t.kanavalahteet.lists}:</span>
				{#each p.listat as l (l)}<br /><span class="muted small osoite">{l}</span>{/each}
			{/if}
			{#if p.tila === 'hylatty' && p.syy}<br /><span class="muted small">{p.syy}</span>{/if}
		</p>
		{#if hylkays === p.palvelin}
			<form
				class="hylkays"
				onsubmit={(e) => {
					e.preventDefault();
					paata(p, 'hylkaa');
				}}
			>
				<label class="field">
					<span>{t.kanavalahteet.reason}</span>
					<input class="input" bind:value={syy} maxlength="300" data-lahde-syy />
				</label>
				<div class="actions">
					<button class="btn danger" type="submit" disabled={busy !== null} data-lahde-hylkaa-vahvista>{t.kanavalahteet.reject}</button>
					<button class="btn quiet" type="button" onclick={() => (hylkays = null)}>{t.omat.close}</button>
				</div>
			</form>
		{:else}
			<div class="actions">
				{#if p.tila !== 'hyvaksytty'}
					<button class="btn primary" type="button" disabled={busy !== null} onclick={() => paata(p, 'hyvaksy')} data-lahde-hyvaksy>
						{t.kanavalahteet.approve}
					</button>
				{/if}
				{#if p.tila !== 'hylatty'}
					<button class="btn danger" type="button" disabled={busy !== null} onclick={() => { hylkays = p.palvelin; syy = ''; }} data-lahde-hylkaa>
						{t.kanavalahteet.reject}
					</button>
				{/if}
			</div>
		{/if}
	</li>
{/snippet}

<section id="kanavalahteet" aria-labelledby="kanavalahteet-otsikko" data-kanavalahteet>
	<h2 id="kanavalahteet-otsikko">{t.kanavalahteet.title}</h2>
	<p class="muted">{t.kanavalahteet.intro}</p>
	{#if failed}
		<p class="notice error">{t.kanavalahteet.failed}</p>
	{:else if !data}
		<p class="muted">…</p>
	{:else if data.palvelimet.length === 0}
		<p class="muted">{t.kanavalahteet.none}</p>
	{:else}
		{#if odottavat.length}
			<p><strong>{t.kanavalahteet.waiting(odottavat.length)}</strong></p>
			<ul class="palvelimet">
				{#each odottavat as p (p.palvelin)}{@render kortti(p)}{/each}
			</ul>
		{/if}
		{#if kasitellyt.length}
			<button class="btn quiet" type="button" aria-expanded={kaikki} onclick={() => (kaikki = !kaikki)}>{t.kanavalahteet.showDecided(kasitellyt.length)}</button>
			{#if kaikki}
				<ul class="palvelimet">
					{#each kasitellyt as p (p.palvelin)}{@render kortti(p)}{/each}
				</ul>
			{/if}
		{/if}
	{/if}

	{#if data?.jaot}
		{@const jaot = data.jaot}
		<div class="oppaat" data-jaot>
			<h3>{t.kanavalahteet.shares}</h3>
			<p class="muted small">{t.kanavalahteet.sharesIntro(jaot.numerot.alku, jaot.numerot.loppu)}</p>
			{#if jaot.kanavat.length === 0}
				<p class="muted">{t.kanavalahteet.sharesNone}</p>
			{:else}
				{#if jaot.odottaa}<p><strong>{t.kanavalahteet.sharesWaiting(jaot.odottaa)}</strong></p>{/if}
				<ul class="palvelimet">
					{#each jaot.kanavat as j (j.id)}
						<li data-jako={j.id} data-jako-tila={j.tila}>
							<p>
								<strong>{j.nimi}</strong>
								<span class="muted"> · {t.kanavalahteet.shareState[j.tila]}{j.numero ? ` · ${j.numero}` : ''}</span><br />
								<span class="muted small">
									{t.kanavalahteet.owner(j.omistaja)} · {j.palvelin} ({t.kanavalahteet.state[j.palvelinTila] ?? j.palvelinTila})
									· {j.toimii === true ? t.omat.works : j.toimii === false ? t.omat.notWorking : t.omat.untested}
									{#if j.pyydetty} · {when(j.pyydetty)}{/if}
								</span>
								{#if j.tila === 'hylatty' && j.syy}<br /><span class="muted small">{j.syy}</span>{/if}
							</p>
							{#if jakoHylkays === j.id}
								<form class="hylkays" onsubmit={(e) => { e.preventDefault(); paataJako(j, false); }}>
									<label class="field">
										<span>{t.kanavalahteet.reason}</span>
										<input class="input" bind:value={jakoSyy} maxlength="300" data-jako-syy />
									</label>
									<div class="actions">
										<button class="btn danger" type="submit" disabled={busy !== null} data-jako-hylkaa-vahvista>{t.kanavalahteet.reject}</button>
										<button class="btn quiet" type="button" onclick={() => (jakoHylkays = null)}>{t.omat.close}</button>
									</div>
								</form>
							{:else}
								<div class="actions">
									{#if j.tila !== 'jaettu'}
										<button class="btn primary" type="button" disabled={busy !== null} onclick={() => paataJako(j, true)} data-jako-hyvaksy>{t.kanavalahteet.approve}</button>
									{/if}
									{#if j.tila !== 'hylatty'}
										<button class="btn danger" type="button" disabled={busy !== null} onclick={() => { jakoHylkays = j.id; jakoSyy = ''; }} data-jako-hylkaa>
											{j.tila === 'jaettu' ? t.kanavalahteet.unshare : t.kanavalahteet.reject}
										</button>
									{/if}
								</div>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</div>
	{/if}

	{#if data?.oppaat}
		{@const o = data.oppaat}
		<div class="oppaat" data-oppaat={o.enabled ? 'on' : 'off'}>
			<h3>{t.kanavalahteet.guides}</h3>
			{#if !o.enabled}
				<p class="muted">{t.kanavalahteet.guidesOff}</p>
			{:else}
				<p class="muted small">{t.kanavalahteet.guidesIntro}</p>
				<p class="small" data-oppaat-tila>
					{#if o.haettu}{t.kanavalahteet.fetched(when(o.haettu), o.ohjelmia ?? 0)}{:else}{t.kanavalahteet.notFetched}{/if}
					{#if o.virhe}<br /><span class="virhe">{t.kanavalahteet.fetchError(o.virhe)}</span>{/if}
					{#if (o.ikaTunteina ?? 0) > 26}<br /><span class="virhe">{t.kanavalahteet.stale}</span>{/if}
					{#if o.hakemisto}<br /><span class="muted">{t.kanavalahteet.catalogue(o.hakemisto.kanavia, o.hakemisto.sivustoja, o.hakemisto.versio)}</span>{/if}
				</p>
				{#if !o.valinnat?.length}
					<p class="muted">{t.kanavalahteet.guidesNone}</p>
				{:else}
					<ul class="palvelimet">
						{#each o.valinnat as v (`${v.tili}|${v.numero}`)}
							<li data-oppaat-valinta={v.site}>
								<p>
									<strong>{v.numero} {v.kanava}</strong> <span class="muted">· {v.tili}</span><br />
									<span class="muted small">{v.nimi} · {v.site} · {v.siteId} · {v.lang} · {t.kanavalahteet.guidePrograms(v.ohjelmia)}{v.viimeisin ? ` · ${when(v.viimeisin)}` : ''}</span>
								</p>
							</li>
						{/each}
					</ul>
				{/if}
			{/if}
		</div>
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 1rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	.small {
		font-size: var(--fs-s);
	}

	.palvelimet {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.9rem;
	}

	.palvelimet li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		flex-wrap: wrap;
	}

	p {
		margin: 0;
	}

	.osoite {
		overflow-wrap: anywhere;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.hylkays {
		display: grid;
		gap: 0.6rem;
		min-width: min(24rem, 100%);
	}

	.oppaat {
		display: grid;
		gap: 0.6rem;
		padding-top: 1rem;
		border-top: 1px solid var(--line);
	}

	h3 {
		font-size: var(--fs-m);
		margin: 0;
	}

	.virhe {
		color: var(--warn, #f0a04b);
	}
</style>
