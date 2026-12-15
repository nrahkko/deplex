<script lang="ts">
	import { onDestroy } from 'svelte';
	import { ApiError, get, post, put } from '$lib/api';
	import { t } from '$lib/i18n';
	import type { Me, Yksityisyys } from '$lib/types';
	import { session } from '$lib/session.svelte';

	// 1.4 (päätös 3.12.2026, suunnitelma 4.4, P1 A): Asetukset → Suositukset ja yksityisyys. Oma profiili muuttaa
	// omansa; lapsiprofiilin asetuksia muuttaa tilin pääprofiili profiilieditorissa (`lapsi` + `vartioitu` = tuore PIN).
	let {
		lapsi = null,
		vartioitu,
		onnotice
	}: {
		lapsi?: { id: string; name: string } | null;
		/** Pääprofiilin tuoretta PIN-koodia vaativa kutsu (lapsiprofiili): virheviesti tai null. */
		vartioitu?: (fn: () => Promise<unknown>) => Promise<string | null>;
		onnotice?: (text: string) => void;
	} = $props();

	const polku = $derived(lapsi ? `/api/profiles/${lapsi.id}/yksityisyys` : '/api/me/yksityisyys');

	let data = $state<Yksityisyys | null>(null);
	let busy = $state(false);
	let error = $state('');
	let dialog = $state<HTMLDialogElement>();
	let arviot = $state(false);
	let kohdat = $state(false);
	let seuranta: ReturnType<typeof setTimeout> | undefined;

	const viesti = (e: unknown, oletus: string): string =>
		e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : oletus;

	/** Kutsu: lapselle pääprofiilin PIN-vartion kautta, omalle suoraan. */
	async function kutsu(fn: () => Promise<unknown>): Promise<string | null> {
		if (vartioitu) return vartioitu(fn);
		try {
			await fn();
			return null;
		} catch (e) {
			return viesti(e, t.yksityisyys.virhe);
		}
	}

	// 0.38.0: tekoäly tälle profiilille (vain kun palvelimella on tekoäly).
	async function asetaTekoaly(kaytossa: boolean): Promise<void> {
		busy = true;
		error = '';
		try {
			await put('/api/me/tekoaly', { kaytossa });
			session.set(await get<Me>('/api/me'));
		} catch (e) {
			error = viesti(e, t.yksityisyys.virhe);
		} finally {
			busy = false;
		}
	}

	// 0.39.0: kielimallin kyvyt tälle profiilille ja pilvipalvelun hyväksynnän peruminen.
	async function asetaKielimalli(muutos: { lisatieto?: boolean; vinkit?: boolean; pilviHyvaksytty?: boolean }): Promise<void> {
		busy = true;
		error = '';
		try {
			await put('/api/me/kielimalli', muutos);
			session.set(await get<Me>('/api/me'));
		} catch (e) {
			error = viesti(e, t.yksityisyys.virhe);
		} finally {
			busy = false;
		}
	}

	async function load(): Promise<void> {
		const problem = await kutsu(async () => (data = await get<Yksityisyys>(polku)));
		if (problem) error = problem;
		seuraa();
	}

	$effect(() => {
		if (polku) load();
	});

	onDestroy(() => clearTimeout(seuranta));

	/** Katselukohtien nollaus etenee taustalla: tila päivitetään, kunnes se on valmis. */
	function seuraa(): void {
		clearTimeout(seuranta);
		if (data?.poisto?.kaynnissa) seuranta = setTimeout(load, 1500);
	}

	async function asetaKeruu(pois: boolean): Promise<void> {
		busy = true;
		error = '';
		const problem = await kutsu(async () => (data = await put<Yksityisyys>(polku, { keruuPois: pois })));
		busy = false;
		if (problem) {
			error = problem;
			await load();
		} else {
			onnotice?.(pois ? t.yksityisyys.keruuPoisTehty : t.yksityisyys.keruuPaalleTehty);
		}
	}

	function avaa(): void {
		arviot = false;
		kohdat = false;
		dialog?.showModal();
	}

	async function poista(): Promise<void> {
		busy = true;
		error = '';
		const problem = await kutsu(async () => {
			await post(`${polku}/poista`, { arviot, katselukohdat: kohdat });
			data = await get<Yksityisyys>(polku);
		});
		busy = false;
		dialog?.close();
		if (problem) {
			error = problem;
		} else {
			onnotice?.(t.yksityisyys.poistettu);
			seuraa();
		}
	}

	const m = $derived(data?.maarat);
</script>

<div class="yksityisyys" data-yksityisyys={lapsi ? 'lapsi' : 'oma'}>
	<div class="info" data-yksityisyys-info>
		<p>{t.yksityisyys.info.suositukset}</p>
		<p>{t.yksityisyys.info.nakyvyys}</p>
		<p>{t.yksityisyys.info.tilastot}</p>
		<p>{t.yksityisyys.info.keruuPois}</p>
		<p class="muted small">{t.yksityisyys.info.varmuuskopiot}</p>
	</div>
	{#if error}<p class="notice error" role="alert">{error}</p>{/if}
	{#if !data}
		{#if !error}<p class="muted">{t.app.loading}</p>{/if}
	{:else}
		<label class="check">
			<input type="checkbox" checked={data.keruuPois} disabled={busy || !data.muokattavissa} data-keruu-pois
				onchange={(e) => asetaKeruu((e.currentTarget as HTMLInputElement).checked)} />
			<span>{t.yksityisyys.keruuPois}</span>
		</label>
		<p class="muted small">{t.yksityisyys.keruuPoisVihje}</p>
		{#if !lapsi && session.me?.ai?.installed}
			<label class="check">
				<input type="checkbox" checked={session.me.ai.profileOn} disabled={busy} data-tekoaly-profiili
					onchange={(e) => asetaTekoaly((e.currentTarget as HTMLInputElement).checked)} />
				<span>{t.yksityisyys.tekoaly}</span>
			</label>
			<p class="muted small">{t.yksityisyys.tekoalyVihje}</p>
		{/if}
		{#if !lapsi && session.me?.aiChat?.available}
			{@const c = session.me.aiChat}
			{#if c.serverInfo}
				<label class="check">
					<input type="checkbox" checked={c.ownInfo} disabled={busy} data-kielimalli-lisatieto
						onchange={(e) => asetaKielimalli({ lisatieto: (e.currentTarget as HTMLInputElement).checked })} />
					<span>{t.kielimalli.settingsInfo}</span>
				</label>
			{/if}
			{#if c.serverTips}
				<label class="check">
					<input type="checkbox" checked={c.ownTips} disabled={busy} data-kielimalli-vinkit
						onchange={(e) => asetaKielimalli({ vinkit: (e.currentTarget as HTMLInputElement).checked })} />
					<span>{t.kielimalli.settingsTips}</span>
				</label>
			{/if}
			<p class="muted small">{t.kielimalli.settingsHint} {c.cloud ? t.kielimalli.cloudTo(c.host ?? '') : t.kielimalli.localTo}</p>
			{#if c.cloud && c.consent}
				<p class="muted small" data-kielimalli-pilvi>{t.kielimalli.settingsCloud(c.host ?? '')}
					<button class="btn small" type="button" disabled={busy} onclick={() => asetaKielimalli({ pilviHyvaksytty: false })} data-kielimalli-peru>{t.kielimalli.revoke}</button></p>
			{/if}
		{/if}
		{#if !data.muokattavissa}
			<p class="muted small" data-yksityisyys-lapsi>{t.yksityisyys.lapsiVihje}</p>
		{:else}
			<div class="row">
				<button class="btn" type="button" disabled={busy || !!data.poisto?.kaynnissa} onclick={avaa} data-poista-katseludata>
					{t.yksityisyys.poista}
				</button>
			</div>
		{/if}
		{#if data.poisto}
			<p class="muted small" role="status" data-poisto-tila={data.poisto.kaynnissa ? 'kaynnissa' : 'valmis'}>
				{data.poisto.kaynnissa
					? t.yksityisyys.nollataan(data.poisto.tehty, data.poisto.yhteensa)
					: data.poisto.virheita
						? t.yksityisyys.nollattuVirheita(data.poisto.virheita)
						: t.yksityisyys.nollattu}
			</p>
		{/if}
	{/if}
</div>

<dialog bind:this={dialog} aria-labelledby={lapsi ? `poisto-${lapsi.id}` : 'poisto-oma'} data-poisto-ikkuna>
	<h2 id={lapsi ? `poisto-${lapsi.id}` : 'poisto-oma'}>{lapsi ? t.yksityisyys.poistoOtsikkoLapsi(lapsi.name) : t.yksityisyys.poistoOtsikko}</h2>
	<p>{t.yksityisyys.aina}</p>
	<ul>
		<li data-poisto-tilastot>{t.yksityisyys.tilastot(m?.tilastot ?? 0)}</li>
		<li>{t.yksityisyys.suositustiedot}</li>
	</ul>
	<p>{t.yksityisyys.valinnaiset}</p>
	<label class="check">
		<input type="checkbox" bind:checked={arviot} data-poista-arviot />
		<span>{t.yksityisyys.arviot(m?.arviot ?? 0)}</span>
	</label>
	<label class="check">
		<input type="checkbox" bind:checked={kohdat} data-poista-kohdat />
		<span>{m?.katselukohdat == null ? t.yksityisyys.kohdatEiMaaraa : t.yksityisyys.kohdat(m.katselukohdat)}</span>
	</label>
	<p class="muted small">{kohdat ? t.yksityisyys.kohdatValittu : t.yksityisyys.kohdatJaavat}</p>
	<p class="muted small">{t.yksityisyys.peruuttamaton}</p>
	<div class="row">
		<button class="btn danger" type="button" disabled={busy} onclick={poista} data-poista-vahvista>{t.yksityisyys.poistaNappi}</button>
		<button class="btn quiet" type="button" onclick={() => dialog?.close()}>{t.settings.cancel}</button>
	</div>
</dialog>

<style>
	.yksityisyys {
		display: grid;
		gap: 0.7rem;
	}

	.info {
		display: grid;
		gap: 0.5rem;
		max-width: 46rem;
	}

	.info p {
		margin: 0;
	}

	.small {
		font-size: var(--fs-s);
	}

	.check {
		display: flex;
		gap: 0.6rem;
		align-items: center;
		margin-top: 0.6rem;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	dialog {
		width: min(34rem, calc(100vw - 2rem));
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 1.6rem 1.7rem 1.4rem;
		box-shadow: var(--shadow);
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}

	dialog h2 {
		margin: 0 0 0.8rem;
		font-size: var(--fs-l, 1.25rem);
	}

	dialog p {
		margin: 0.5rem 0;
	}

	dialog .check + .check {
		margin-top: 0.3rem;
	}

	dialog ul {
		margin: 0.3rem 0 0.8rem;
		padding-left: 1.2rem;
		display: grid;
		gap: 0.3rem;
	}

	dialog .row {
		margin-top: 1rem;
	}
</style>
