<script lang="ts">
	import { tick } from 'svelte';
	import { ApiError, del, get, post, postBlob } from '$lib/api';
	import { t } from '$lib/i18n';
	import { closeTekstitys, tekstitys, vertaaNimia, type HakuVastaus, type Lisatty, type Muutos, type TekstitysTila, type Tulos } from '$lib/tekstitys.svelte';
	import Icon from './Icon.svelte';

	// Tekstitysten haku ja lisäys (beta.39): lisätyt, haku palveluntarjoajalta ja oma tiedosto samassa ikkunassa.
	// Ikkuna asetellaan kerran asetteluun; avataan `openTekstitys(...)`-kutsulla.

	let dialog = $state<HTMLDialogElement>();
	let tila = $state<TekstitysTila | null>(null);
	let kieli = $state('fin');
	let hakee = $state(false);
	let tulokset = $state<Tulos[] | null>(null);
	let tiedostonimi = $state<string | null>(null);
	let tuloskieli = $state('fin');
	let kesken = $state<string | null>(null);
	let viesti = $state('');
	let virhe = $state('');
	let muutokset: Muutos[] = [];
	let tiedosto = $state<HTMLInputElement>();

	const id = $derived(tekstitys.itemId);
	const kielet = $derived(tila?.languages ?? ['fin']);
	const kielinimi = (code: string): string => (t.item.languages as Record<string, string>)[code] ?? code;

	$effect(() => {
		if (tekstitys.isOpen) valmistele();
	});

	async function valmistele(): Promise<void> {
		tila = null;
		tulokset = null;
		tiedostonimi = null;
		kesken = null;
		viesti = '';
		virhe = '';
		muutokset = [];
		kieli = tekstitys.language || 'fin';
		await tick();
		if (dialog && !dialog.open) dialog.showModal();
		await lataaTila();
	}

	async function lataaTila(): Promise<void> {
		try {
			tila = await get<TekstitysTila>(`/api/items/${id}/tekstitykset`);
			if (tila.languages && !tila.languages.includes(kieli)) kieli = tila.languages[0];
		} catch (e) {
			virhe = virheTeksti(e);
		}
	}

	function virheTeksti(e: unknown): string {
		if (e instanceof ApiError) {
			if (e.status === 429) return t.tekstitys.errors.quota;
			if (e.status === 413) return t.tekstitys.errors.big;
			if (e.status === 409 || e.status === 400) return t.tekstitys.errors.invalid;
			if (e.status === 403) return t.tekstitys.errors.forbidden;
			if (e.status === 502) return t.tekstitys.errors.search;
		}
		return t.tekstitys.errors.generic;
	}

	async function hae(): Promise<void> {
		hakee = true;
		virhe = '';
		viesti = '';
		try {
			const r = await get<HakuVastaus>(`/api/items/${id}/tekstitykset/haku?kieli=${encodeURIComponent(kieli)}`);
			tulokset = r.results;
			tiedostonimi = r.fileName ?? null;
			tuloskieli = kieli;
		} catch (e) {
			tulokset = null;
			virhe = e instanceof ApiError && e.status === 400 ? t.tekstitys.errors.invalid : virheTeksti(e);
		} finally {
			hakee = false;
		}
	}

	function tulos(status: string, language: string): void {
		if (status === 'exists') {
			viesti = t.tekstitys.exists;
			return;
		}
		viesti = status === 'pending' ? t.tekstitys.pending : t.tekstitys.added;
		muutokset.push({ language, action: 'added' });
	}

	async function lisaa(r: Tulos): Promise<void> {
		kesken = r.id;
		virhe = '';
		viesti = '';
		try {
			const res = await post<{ status: string }>(`/api/items/${id}/tekstitykset`, {
				tarjoaja: 'opensubtitles',
				tunniste: r.id,
				kieli: tuloskieli,
				kuulovammaisille: r.hearingImpaired,
				julkaisu: r.release
			});
			tulos(res.status, tuloskieli);
			await lataaTila();
		} catch (e) {
			virhe = virheTeksti(e);
		} finally {
			kesken = null;
		}
	}

	async function lataaOma(): Promise<void> {
		const file = tiedosto?.files?.[0];
		if (!file) return;
		kesken = 'oma';
		virhe = '';
		viesti = '';
		try {
			const res = await postBlob<{ status: string }>(`/api/items/${id}/tekstitykset/tiedosto?kieli=${encodeURIComponent(kieli)}`, file);
			tulos(res.status, kieli);
			await lataaTila();
		} catch (e) {
			virhe = virheTeksti(e);
		} finally {
			kesken = null;
			if (tiedosto) tiedosto.value = '';
		}
	}

	async function poista(rivi: Lisatty): Promise<void> {
		kesken = rivi.id;
		virhe = '';
		viesti = '';
		try {
			await del(`/api/items/${id}/tekstitykset/${rivi.id}`);
			viesti = t.tekstitys.removed;
			muutokset.push({ language: rivi.language, action: 'removed' });
			await lataaTila();
		} catch (e) {
			virhe = virheTeksti(e);
		} finally {
			kesken = null;
		}
	}

	function suljettu(): void {
		const changes = muutokset;
		muutokset = [];
		const cb = tekstitys.onClose;
		closeTekstitys();
		if (changes.length) cb?.(changes);
	}

	function sulje(): void {
		dialog?.close();
	}
</script>

<dialog bind:this={dialog} onclose={suljettu} aria-labelledby="teksti-otsikko" data-testid="tekstitys-ikkuna">
	<div class="wrap">
		<header>
			<span class="badge" aria-hidden="true"><Icon name="subtitles" size="1.5em" /></span>
			<div>
				<h2 id="teksti-otsikko">{t.tekstitys.title}</h2>
				<p class="muted name">{t.tekstitys.forItem(tekstitys.title)}</p>
			</div>
		</header>

		{#if viesti}<p class="notice ok" role="status" data-testid="tekstitys-viesti">{viesti}</p>{/if}
		{#if virhe}<p class="notice error" role="alert" data-testid="tekstitys-virhe">{virhe}</p>{/if}

		{#if tila?.added}
			<section aria-labelledby="teksti-lisatyt">
				<h3 id="teksti-lisatyt">{t.tekstitys.addedList}</h3>
				{#if tila.added.length}
					<ul class="list" data-testid="tekstitys-lisatyt">
						{#each tila.added as r (r.id)}
							<li>
								<div class="what">
									<strong>{kielinimi(r.language)}</strong>{#if r.hearingImpaired}<span class="tag">{t.tekstitys.hearingImpaired}</span>{/if}
									<span class="muted small">{r.release ?? t.tekstitys.own} · {r.source === 'automaatti' ? t.tekstitys.autoAdded : t.tekstitys.addedBy(r.addedBy)}</span>
								</div>
								{#if r.canDelete}
									<button class="btn quiet" type="button" disabled={kesken === r.id} onclick={() => poista(r)}>{t.tekstitys.remove}</button>
								{/if}
							</li>
						{/each}
					</ul>
				{:else}
					<p class="muted">{t.tekstitys.none}</p>
				{/if}
			</section>
		{/if}

		<section class="search" aria-labelledby="teksti-haku">
			<h3 id="teksti-haku">{t.tekstitys.results}</h3>
			<div class="row">
				<label class="field lang">
					<span>{t.tekstitys.language}</span>
					<select class="input" bind:value={kieli} data-testid="tekstitys-kieli">
						{#each kielet as k (k)}<option value={k}>{kielinimi(k)}</option>{/each}
					</select>
				</label>
				<button class="btn primary" type="button" disabled={hakee || !tila} onclick={hae} data-testid="tekstitys-hae">
					{hakee ? t.tekstitys.searching : t.tekstitys.search}
				</button>
			</div>
			{#if tulokset}
				{#if tulokset.length}
					{#if tiedostonimi}
						<div class="file" data-testid="tekstitys-tiedostonimi">
							<span class="muted small">{t.tekstitys.fileName}</span>
							<code>{tiedostonimi}</code>
							<span class="muted small">{t.tekstitys.fileNameHint}</span>
						</div>
					{/if}
					<ul class="list" data-testid="tekstitys-tulokset">
						{#each tulokset as r (r.id)}
							<li>
								<div class="what">
									<strong class="release">{#each vertaaNimia(tiedostonimi, r.release || r.title || '') as o}{#if o.sama}<mark>{o.teksti}</mark>{:else}{o.teksti}{/if}{/each}</strong>
									<span class="muted small">
										{#if r.fileMatch}<span class="tag good" data-testid="tekstitys-tasmaa">{t.tekstitys.fileMatch}</span>{/if}
										{#if r.trusted}<span class="tag good">{t.tekstitys.trusted}</span>{/if}
										{#if r.hearingImpaired}<span class="tag">{t.tekstitys.hearingImpaired}</span>{/if}
										{t.tekstitys.downloads(r.downloads)}{#if r.year} · {r.year}{/if}
									</span>
								</div>
								<button class="btn" type="button" disabled={kesken !== null} onclick={() => lisaa(r)} data-testid="tekstitys-lisaa">
									{kesken === r.id ? t.tekstitys.adding : t.tekstitys.add}
								</button>
							</li>
						{/each}
					</ul>
				{:else}
					<p class="muted" data-testid="tekstitys-ei-tuloksia">{t.tekstitys.noResults}</p>
				{/if}
			{/if}
		</section>

		<section class="own" aria-labelledby="teksti-oma">
			<h3 id="teksti-oma">{t.tekstitys.own}</h3>
			<p class="muted small">{t.tekstitys.ownHint}</p>
			<div class="row">
				<input class="input" type="file" accept=".srt,.vtt,text/plain,text/vtt" bind:this={tiedosto} aria-label={t.tekstitys.chooseFile} data-testid="tekstitys-tiedosto" />
				<button class="btn" type="button" disabled={kesken !== null} onclick={lataaOma} data-testid="tekstitys-lataa">
					{kesken === 'oma' ? t.tekstitys.adding : t.tekstitys.add}
				</button>
			</div>
		</section>

		{#if tila?.quota}<p class="muted small">{t.tekstitys.quotaLine(tila.quota.profileLeft, tila.quota.serverLeft)}</p>{/if}

		<div class="actions">
			<button class="btn quiet" type="button" onclick={sulje} data-autofocus>{t.tekstitys.close}</button>
		</div>
	</div>
</dialog>

<style>
	dialog {
		width: min(38rem, calc(100vw - 2rem));
		max-height: calc(100dvh - 2rem);
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 0;
		box-shadow: var(--shadow);
		overflow: auto;
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}

	.wrap {
		display: grid;
		gap: 1.1rem;
		padding: 1.5rem 1.6rem 1.3rem;
	}

	header {
		display: flex;
		align-items: center;
		gap: 0.85rem;
	}

	h2 {
		font-size: var(--fs-xl);
		line-height: 1.2;
	}

	h3 {
		font-size: var(--fs-m, 1.05rem);
		margin-bottom: 0.4rem;
	}

	.name {
		margin-top: 0.15rem;
	}

	.badge {
		display: grid;
		place-items: center;
		width: 2.8rem;
		height: 2.8rem;
		flex: none;
		border-radius: 50%;
		background: color-mix(in oklab, var(--sun) 18%, transparent);
		color: var(--sun);
	}

	.list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
	}

	.list li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.8rem;
		padding: 0.55rem 0.7rem;
		border: 1px solid var(--line);
		border-radius: 10px;
	}

	.what {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.release {
		overflow-wrap: anywhere;
	}

	.file {
		display: grid;
		gap: 0.2rem;
		margin-bottom: 0.6rem;
		padding: 0.55rem 0.7rem;
		border: 1px dashed var(--line);
		border-radius: 10px;
	}

	.file code {
		overflow-wrap: anywhere;
		font-size: 0.9rem;
	}

	/* Julkaisunimen osa, joka löytyy myös tiedoston nimestä: tausta + lihavointi, ei pelkkä väri. */
	mark {
		background: color-mix(in oklab, var(--sun) 38%, transparent);
		color: inherit;
		font-weight: 800;
		border-radius: 3px;
		padding: 0 0.1em;
	}

	.small {
		font-size: 0.88rem;
	}

	.tag {
		display: inline-block;
		margin-right: 0.4rem;
		padding: 0.05rem 0.5rem;
		border-radius: 999px;
		border: 1px solid var(--line);
		font-size: 0.8rem;
	}

	.tag.good {
		border-color: color-mix(in oklab, var(--sun) 55%, transparent);
		color: var(--sun);
	}

	.row {
		display: flex;
		align-items: flex-end;
		gap: 0.7rem;
		flex-wrap: wrap;
		margin-bottom: 0.6rem;
	}

	.field.lang {
		display: grid;
		gap: 0.25rem;
		min-width: 11rem;
	}

	.notice {
		padding: 0.55rem 0.8rem;
		border-radius: 10px;
		border: 1px solid var(--line);
	}

	.notice.ok {
		border-color: color-mix(in oklab, var(--sun) 50%, transparent);
	}

	.actions {
		display: flex;
		justify-content: flex-end;
	}
</style>
