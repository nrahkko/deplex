<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { ApiError, del, get, post, put } from '$lib/api';
	import { dateLocale, t, timeOfDay } from '$lib/i18n';
	import Icon from './Icon.svelte';
	import YksityinenPin, { type Tila as PinTila } from './YksityinenPin.svelte';
	import OpasValinta, { type Opas } from './OpasValinta.svelte';

	// Omat kanavat (beta.27, päätös 1.11.2026: A, kaikki tilit, pääprofiili). Tilin pääprofiili lisää
	// M3U-listan ja valitsee kanavat. Ne näkyvät vain tilin aikuisten profiileille kanavalistan
	// lopussa. Uuden lähetyspalvelimen hyväksyy ylläpitäjä (lähetys kulkee kodin palvelimen kautta).
	// beta.31 (päätös 2.11.2026): yksityinen PIN listojen yläreunassa. Kun PIN on asetettu, hallinta on
	// lukossa ilman avausta, ja yksityisiksi merkityt kanavat näkyvät vain avattuna.

	type Lahde = { id: string; nimi: string; osoite: string; haettu: string | null; kanavia: number; ohitettu: number; valittuja: number };
	type Kanava = {
		id: string;
		lahde: string;
		nimi: string;
		numero: number;
		ryhma: string | null;
		palvelin: string;
		tila: 'odottaa' | 'hyvaksytty' | 'hylatty';
		palvelinSyy: string | null;
		toimii: boolean | null;
		syy: string | null;
		yksityinen: boolean;
		/** beta.35: kanavalle valittu ohjelmaopas. */
		opas?: Opas;
		/** beta.37: jako kaikille: ei / odottaa / jaettu / hylatty, numero 700–799 muille. */
		jako?: { tila: 'ei' | 'odottaa' | 'jaettu' | 'hylatty'; numero: number | null; syy: string | null; pyydetty: string | null };
	};
	type Yksityisyys = { pin: boolean; auki: boolean; asti: string | null; kesto: number };
	type Tila = {
		lahteet: Lahde[];
		kanavat: Kanava[];
		rajat: { lahteita: number; valittuja: number; oppaita?: number };
		yksityisyys: Yksityisyys;
		/** beta.35: ohjelmaopas omille kanaville käytössä (media-epg). */
		opas?: boolean;
	};
	type Lukittu = { lukittu: true; yksityisyys: Yksityisyys };
	type Rivi = { i: number; nimi: string; ryhma: string | null; palvelin: string; valittu: boolean };
	type Sivu = { kanavat: Rivi[]; yhteensa: number; sivu: number; sivuja: number; ryhmat: { nimi: string; kanavia: number }[] };
	type Paivitys = {
		kanavia: number;
		muuttuneet: { kanava: string; nimi: string; uusi: number }[];
		poistuneet: { kanava: string; nimi: string }[];
	};

	let data = $state<Tila | null>(null);
	let lukittu = $state(false);
	let failed = $state(false);
	let pinDialog = $state<YksityinenPin>();
	let opasDialog = $state<OpasValinta>();
	/** Valitut lisätään yksityisinä (oletus, kun PIN on asetettu). */
	let yksityisina = $state(true);
	let busy = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let error = $state<string | null>(null);

	let nimi = $state('');
	let osoite = $state('');

	let auki = $state<string | null>(null);
	let sivu = $state<Sivu | null>(null);
	let haku = $state('');
	let ryhma = $state('');
	let sivuNro = $state(0);
	let valitut = $state<Set<number>>(new Set());
	let paivitys = $state<{ lahde: string; tulos: Paivitys } | null>(null);

	function viesti(e: unknown): string {
		// Avaus vanheni kesken (30 min): näytetään lukitus.
		if (e instanceof ApiError && e.code === 'pin_required') {
			load();
			return t.yksityinen.lockedNote;
		}
		if (e instanceof ApiError && e.data && typeof e.data.message === 'string') return e.data.message;
		return t.omat.failed;
	}

	async function load(): Promise<void> {
		try {
			const r = await get<Tila | Lukittu>('/api/livetv/omat');
			if ('lukittu' in r) {
				lukittu = true;
				data = null;
				auki = null;
				sivu = null;
			} else {
				lukittu = false;
				data = r;
			}
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load().then(() => {
			// Paluu uudesta kirjautumisesta (unohtunut yksityinen PIN): uusi PIN heti.
			if (page.url.searchParams.get('yksityinenpin') === '1') {
				const url = new URL(page.url);
				url.searchParams.delete('yksityinenpin');
				goto(url, { replaceState: true, keepFocus: true, noScroll: true });
				pinDialog?.open('unohtui');
			}
		});
	});

	function pinValmis(tila: PinTila, vastaus: unknown): void {
		error = null;
		if (tila === 'avaa') {
			notice = null;
			load();
			return;
		}
		data = vastaus as Tila;
		lukittu = false;
		notice = tila === 'poista' ? t.yksityinen.removed : t.yksityinen.saved;
	}

	async function lukitse(): Promise<void> {
		await post('/api/livetv/omat/yksityisyys/lukitse').catch(() => {});
		notice = error = null;
		await load();
	}

	async function yksityiseksi(k: Kanava, on: boolean): Promise<void> {
		busy = `kanava-${k.id}`;
		error = notice = null;
		try {
			data = await put<Tila>(`/api/livetv/omat/kanavat/${k.id}/yksityinen`, { yksityinen: on });
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	async function lisaa(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		busy = 'lisaa';
		error = notice = null;
		try {
			const r = await post<{ id: string; kanavia: number; ohitettu: number }>('/api/livetv/omat/lahteet', { nimi: nimi.trim(), osoite: osoite.trim() });
			notice = t.omat.added(r.kanavia, r.ohitettu);
			nimi = osoite = '';
			await load();
			await avaa(r.id);
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	async function haeSivu(): Promise<void> {
		if (!auki) return;
		const q = new URLSearchParams({ sivu: String(sivuNro) });
		if (haku.trim()) q.set('haku', haku.trim());
		if (ryhma) q.set('ryhma', ryhma);
		try {
			sivu = await get<Sivu>(`/api/livetv/omat/lahteet/${auki}/kanavat?${q}`);
		} catch (err) {
			error = viesti(err);
		}
	}

	async function avaa(id: string): Promise<void> {
		if (auki === id) {
			auki = null;
			sivu = null;
			return;
		}
		auki = id;
		haku = ryhma = '';
		sivuNro = 0;
		valitut = new Set();
		await haeSivu();
	}

	function vaihda(i: number, on: boolean): void {
		const s = new Set(valitut);
		if (on) s.add(i);
		else s.delete(i);
		valitut = s;
	}

	async function valitse(lahde: string, lisaa: number[], poista: string[] = [], yks = data?.yksityisyys.pin === true && yksityisina): Promise<void> {
		busy = 'valitse';
		error = notice = null;
		try {
			data = await put<Tila>(`/api/livetv/omat/lahteet/${lahde}/valinnat`, { lisaa, poista, yksityisina: yks });
			valitut = new Set();
			await haeSivu();
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	async function paivita(l: Lahde): Promise<void> {
		busy = `paivita-${l.id}`;
		error = notice = null;
		try {
			const tulos = await post<Paivitys>(`/api/livetv/omat/lahteet/${l.id}/paivita`);
			notice = t.omat.refreshed(tulos.kanavia);
			paivitys = tulos.muuttuneet.length || tulos.poistuneet.length ? { lahde: l.id, tulos } : null;
			await load();
			if (auki === l.id) await haeSivu();
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	async function poistaLahde(l: Lahde): Promise<void> {
		if (!confirm(t.omat.removeListConfirm(l.nimi))) return;
		busy = `poista-${l.id}`;
		try {
			await del(`/api/livetv/omat/lahteet/${l.id}`);
			if (auki === l.id) auki = null;
			await load();
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	async function poistaKanava(k: Kanava): Promise<void> {
		busy = `kanava-${k.id}`;
		try {
			await del(`/api/livetv/omat/kanavat/${k.id}`);
			await load();
			if (auki) await haeSivu();
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	// beta.37: jako kaikille (omistaja ehdottaa, ylläpitäjä hyväksyy; ylläpitäjän oma heti).
	async function jaa(k: Kanava, on: boolean): Promise<void> {
		busy = `kanava-${k.id}`;
		error = notice = null;
		try {
			data = await put<Tila>(`/api/livetv/omat/kanavat/${k.id}/jako`, { jaa: on });
			const uusi = data.kanavat.find((x) => x.id === k.id)?.jako?.tila;
			notice = !on ? t.jako.unshared : uusi === 'jaettu' ? t.jako.sharedNow : t.jako.requested;
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	function jakoRivi(k: Kanava): string {
		const j = k.jako;
		if (!j || j.tila === 'ei') return '';
		if (j.tila === 'jaettu') return t.jako.sharedLine(j.numero ?? 0);
		if (j.tila === 'odottaa') return t.jako.pendingLine;
		return t.jako.rejectedLine(j.syy ?? '');
	}

	async function kokeile(k: Kanava): Promise<void> {
		busy = `kanava-${k.id}`;
		try {
			await post(`/api/livetv/omat/kanavat/${k.id}/kokeile`);
			await load();
		} catch (err) {
			error = viesti(err);
		} finally {
			busy = null;
		}
	}

	const ryhmaNimi = (g: string) => (g === '' ? t.omat.noGroup : g);

	// beta.35: opasvalinta tallennettu tai poistettu → rivi ajan tasalle ilman koko latausta.
	function opasValmis(kanava: string, opas: Opas, viesti: string): void {
		if (data) data = { ...data, kanavat: data.kanavat.map((k) => (k.id === kanava ? { ...k, opas } : k)) };
		notice = viesti;
		error = null;
	}

	function opasRivi(k: Kanava): string {
		if (!k.opas) return '';
		const o = k.opas;
		const tila = o.ohjelmia > 0 ? t.opas.programs(o.ohjelmia, when(o.viimeisin)) : o.viimeisin ? t.opas.noPrograms : t.opas.waiting;
		return `${t.opas.current(o.nimi, o.site)} · ${tila}`;
	}
</script>

<section class="omat" aria-labelledby="omat-otsikko" data-omat>
	<h2 id="omat-otsikko" class="sr-only">{t.omat.heading}</h2>
	<p class="muted">{t.omat.intro}</p>
	<p class="notice">{t.omat.legal}</p>

	{#if notice}<p class="notice" role="status" data-omat-ilmoitus>{notice}</p>{/if}
	{#if error}<p class="notice error" role="alert" data-omat-virhe>{error}</p>{/if}

	{#if lukittu}
		<div class="lukossa" data-omat-lukossa>
			<p><Icon name="lock" size="1em" /> {t.yksityinen.lockedNote}</p>
			<div class="actions">
				<button class="btn primary" type="button" onclick={() => pinDialog?.open('avaa')} data-omat-avaa-pin>{t.yksityinen.unlock}</button>
			</div>
		</div>
	{:else}
	<form class="lisays" onsubmit={lisaa}>
		<label class="field">
			<span>{t.omat.listName}</span>
			<input class="input" bind:value={nimi} maxlength="80" required data-omat-nimi />
		</label>
		<label class="field url">
			<span>{t.omat.listUrl}</span>
			<input class="input" type="url" bind:value={osoite} maxlength="2048" required placeholder="https://…/lista.m3u" data-omat-osoite />
		</label>
		<button class="btn primary" type="submit" disabled={busy !== null} data-omat-lisaa>
			{busy === 'lisaa' ? t.omat.adding : t.omat.add}
		</button>
	</form>
	{#if data}<p class="muted small">{t.omat.limits(data.rajat.lahteita, data.rajat.valittuja)}</p>{/if}

	{#if failed}
		<p class="notice error">{t.omat.failed}</p>
	{:else if !data}
		<p class="muted">…</p>
	{:else}
		<h3>{t.omat.lists}</h3>
		<!-- beta.31: yksityisyys listojen yläreunassa (pyyntö: "aseta pin"). -->
		<div class="yksityisyys" data-omat-yksityisyys={data.yksityisyys.pin ? (data.yksityisyys.auki ? 'auki' : 'lukossa') : 'ei'}>
			<p>
				<strong><Icon name="lock" size="0.95em" /> {t.yksityinen.title}</strong><br />
				<span class="muted small">
					{#if data.yksityisyys.pin && data.yksityisyys.asti}
						{t.yksityinen.openUntil(timeOfDay(data.yksityisyys.asti))}
					{:else}
						{t.yksityinen.intro}
					{/if}
				</span>
			</p>
			<div class="actions">
				{#if !data.yksityisyys.pin}
					<button class="btn primary" type="button" onclick={() => pinDialog?.open('aseta')} data-omat-aseta-pin>{t.yksityinen.setPin}</button>
				{:else}
					<button class="btn" type="button" onclick={lukitse} data-omat-lukitse>{t.yksityinen.lock}</button>
					<button class="btn quiet" type="button" onclick={() => pinDialog?.open('vaihda')} data-omat-vaihda-pin>{t.yksityinen.change}</button>
					<button class="btn quiet" type="button" onclick={() => pinDialog?.open('poista')} data-omat-poista-pin>{t.yksityinen.remove}</button>
				{/if}
			</div>
		</div>
		{#if data.lahteet.length === 0}
			<p class="muted">{t.omat.noLists}</p>
		{:else}
			<ul class="lahteet">
				{#each data.lahteet as l (l.id)}
					<li data-omat-lahde={l.id}>
						<div class="rivi">
							<p>
								<strong>{l.nimi}</strong><br />
								<span class="muted small osoite">{l.osoite}</span><br />
								<span class="muted small">{t.omat.counts(l.kanavia, l.valittuja)} · {t.omat.fetched(when(l.haettu))}</span>
								{#if l.ohitettu > 0}<br /><span class="muted small">{t.omat.skippedNote(l.ohitettu)}</span>{/if}
							</p>
							<div class="actions">
								<button class="btn" type="button" aria-expanded={auki === l.id} onclick={() => avaa(l.id)} data-omat-avaa>
									{auki === l.id ? t.omat.close : t.omat.choose}
								</button>
								<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => paivita(l)} data-omat-paivita>{t.omat.refresh}</button>
								<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => poistaLahde(l)}>{t.omat.removeList}</button>
							</div>
						</div>

						{#if paivitys?.lahde === l.id}
							<ul class="muutokset" data-omat-muutokset>
								{#each paivitys.tulos.muuttuneet as m (m.kanava)}
									<li>
										<span>{m.nimi} · <span class="muted">{t.omat.changed}</span></span>
										<button class="btn quiet" type="button" disabled={busy !== null}
											onclick={() => valitse(l.id, [m.uusi], [m.kanava], data?.kanavat.find((x) => x.id === m.kanava)?.yksityinen ?? false).then(() => (paivitys = null))}>{t.omat.useNew}</button>
									</li>
								{/each}
								{#each paivitys.tulos.poistuneet as m (m.kanava)}
									<li><span>{m.nimi} · <span class="muted">{t.omat.gone}</span></span></li>
								{/each}
							</ul>
						{/if}

						{#if auki === l.id && sivu}
							<div class="valinta" data-omat-valinta>
								<div class="suodatus">
									<label class="field">
										<span>{t.omat.search}</span>
										<input class="input" type="search" bind:value={haku} oninput={() => { sivuNro = 0; haeSivu(); }} data-omat-haku />
									</label>
									<label class="field">
										<span>{t.omat.group}</span>
										<select class="input" bind:value={ryhma} onchange={() => { sivuNro = 0; haeSivu(); }}>
											<option value="">{t.omat.allGroups}</option>
											{#each sivu.ryhmat as g (g.nimi)}
												<option value={g.nimi}>{ryhmaNimi(g.nimi)} ({g.kanavia})</option>
											{/each}
										</select>
									</label>
								</div>
								<p class="muted small">{t.omat.found(sivu.yhteensa)}</p>
								<ul class="ehdokkaat">
									{#each sivu.kanavat as k (k.i)}
										<li>
											<label>
												<input type="checkbox" disabled={k.valittu} checked={k.valittu || valitut.has(k.i)}
													onchange={(e) => vaihda(k.i, (e.currentTarget as HTMLInputElement).checked)} data-omat-ehdokas={k.i} />
												<span>{k.nimi}</span>
												<span class="muted small">{k.ryhma ?? ''} · {k.palvelin}{k.valittu ? ` · ${t.omat.chosen}` : ''}</span>
											</label>
										</li>
									{/each}
								</ul>
								{#if sivu.sivuja > 1}
									<div class="actions">
										<button class="btn quiet" type="button" disabled={sivuNro === 0} onclick={() => { sivuNro -= 1; haeSivu(); }}>{t.omat.prev}</button>
										<span class="muted small">{t.omat.page(sivuNro + 1, sivu.sivuja)}</span>
										<button class="btn quiet" type="button" disabled={sivuNro + 1 >= sivu.sivuja} onclick={() => { sivuNro += 1; haeSivu(); }}>{t.omat.next}</button>
									</div>
								{/if}
								<div class="actions">
									<button class="btn primary" type="button" disabled={valitut.size === 0 || busy !== null}
										onclick={() => valitse(l.id, [...valitut])} data-omat-lisaa-valitut>
										{busy === 'valitse' ? t.omat.testing : t.omat.addChosen(valitut.size)}
									</button>
									{#if data.yksityisyys.pin}
										<label class="yksvalinta">
											<input type="checkbox" bind:checked={yksityisina} data-omat-yksityisina />
											<span><Icon name="lock" size="0.9em" /> {t.yksityinen.addPrivate}</span>
										</label>
									{/if}
								</div>
							</div>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}

		<h3>{t.omat.channels}</h3>
		{#if data.kanavat.length === 0}
			<p class="muted">{t.omat.noChannels}</p>
		{:else}
			<ol class="kanavat">
				{#each data.kanavat as k (k.id)}
					<li data-omat-kanava={k.id}>
						<p>
							<span class="numero">{k.numero}</span>
							<strong>{k.nimi}</strong>
							{#if k.yksityinen}<span class="yksmerkki" data-omat-yksityinen><Icon name="lock" size="0.85em" /> {t.yksityinen.badge}</span>{/if}
							<span class="muted small">· {k.palvelin}</span><br />
							<span class="tila {k.tila}" data-omat-tila={k.tila}>
								{k.tila === 'hyvaksytty' ? t.omat.approved : k.tila === 'hylatty' ? t.omat.rejected : t.omat.pending}{k.tila === 'hylatty' && k.palvelinSyy ? `: ${k.palvelinSyy}` : ''}
							</span>
							<span class="muted small">
								· {k.toimii === true ? t.omat.works : k.toimii === false ? `${t.omat.notWorking}: ${k.syy ?? ''}` : t.omat.untested}
							</span>
							{#if k.opas}<br /><span class="muted small" data-omat-opas={k.opas.site}>{opasRivi(k)}</span>{/if}
							{#if k.jako && k.jako.tila !== 'ei'}<br /><span class="small jako {k.jako.tila}" data-omat-jako={k.jako.tila}>{jakoRivi(k)}</span>{/if}
						</p>
						<div class="actions">
							{#if data.opas}
								<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => opasDialog?.open(k.id, k.nimi)} data-omat-opas-nappi>
									{t.opas.button}
								</button>
							{/if}
							{#if data.yksityisyys.pin}
								<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => yksityiseksi(k, !k.yksityinen)} data-omat-yksityiseksi>
									{k.yksityinen ? t.yksityinen.makePublic : t.yksityinen.makePrivate}
								</button>
							{/if}
							{#if !k.yksityinen}
								{#if k.jako?.tila === 'jaettu' || k.jako?.tila === 'odottaa'}
									<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => jaa(k, false)} data-omat-jako-peru>{t.jako.unshare}</button>
								{:else}
									<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => jaa(k, true)} data-omat-jako-nappi>{t.jako.share}</button>
								{/if}
							{/if}
							<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => kokeile(k)}>{t.omat.retest}</button>
							<button class="btn quiet" type="button" disabled={busy !== null} onclick={() => poistaKanava(k)}>{t.omat.remove}</button>
						</div>
					</li>
				{/each}
			</ol>
		{/if}
	{/if}
	{/if}
</section>

<YksityinenPin bind:this={pinDialog} ondone={pinValmis} />
<OpasValinta bind:this={opasDialog} ondone={opasValmis} />

<style>
	.omat {
		display: grid;
		gap: 1rem;
		max-width: 60rem;
	}

	.jako.jaettu {
		color: var(--sun);
	}

	.jako.hylatty {
		color: var(--warn, #f0a04b);
	}

	h3 {
		font-size: var(--fs-l);
		margin-top: 0.8rem;
	}

	.small {
		font-size: var(--fs-s);
	}

	.lisays {
		display: grid;
		grid-template-columns: minmax(10rem, 1fr) minmax(16rem, 2fr) auto;
		gap: 0.8rem;
		align-items: end;
	}

	@media (max-width: 720px) {
		.lisays {
			grid-template-columns: 1fr;
		}
	}

	.lahteet,
	.kanavat,
	.ehdokkaat,
	.muutokset {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.8rem;
	}

	.lahteet > li {
		display: grid;
		gap: 0.8rem;
		padding: 0.9rem 1rem;
		border: 1px solid var(--line);
		border-radius: 8px;
	}

	.rivi,
	.kanavat li,
	.muutokset li {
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
		align-items: center;
	}

	.valinta {
		display: grid;
		gap: 0.8rem;
	}

	.suodatus {
		display: grid;
		grid-template-columns: 2fr 1fr;
		gap: 0.8rem;
	}

	.ehdokkaat {
		gap: 0.3rem;
		max-height: 26rem;
		overflow: auto;
	}

	.ehdokkaat label {
		display: flex;
		gap: 0.6rem;
		align-items: center;
		flex-wrap: wrap;
		padding: 0.3rem 0;
	}

	.numero {
		display: inline-block;
		min-width: 3.2rem;
		color: var(--frost);
		font-variant-numeric: tabular-nums;
	}

	.tila {
		font-size: var(--fs-s);
	}

	.yksityisyys,
	.lukossa {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		flex-wrap: wrap;
		padding: 0.9rem 1rem;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: color-mix(in oklab, var(--night-2) 60%, transparent);
	}

	.yksmerkki {
		margin-left: 0.5rem;
		font-size: var(--fs-s);
		color: var(--sun);
	}

	.yksvalinta {
		display: flex;
		gap: 0.5rem;
		align-items: center;
	}

	.tila.odottaa {
		color: var(--frost);
	}

	.tila.hylatty {
		color: var(--snow);
	}

	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
		white-space: nowrap;
	}
</style>
