<script lang="ts">
	import { tick } from 'svelte';
	import { ApiError, del, get, put, sized } from '$lib/api';
	import { t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	// beta.61 (päätös 11.11.2026): TV-tallenteen tunnistuksen korjaus. Aikuisen profiili valitsee oikean elokuvan
	// tai poistaa tunnistuksen. Tallennetiedostoon ja Jellyfiniin ei kosketa; tiedot ovat ytimen omat.

	// 1.12.0: myös sarjat (type = series).
	type Tulos = { type: 'movie' | 'series'; tmdbId: number; title: string; originalTitle: string | null; year: number | null; overview: string | null; poster: string | null };

	let { itemId, nykyinen, tila, laji = 'movie', onvalmis }: { itemId: string; nykyinen: number | null; tila: string; laji?: string; onvalmis: () => void } = $props();

	let dialog = $state<HTMLDialogElement>();
	let sana = $state('');
	let tulokset = $state<Tulos[] | null>(null);
	let haetaan = $state(false);
	let tallentaa = $state(false);
	let virhe = $state('');

	async function hae(alku = false): Promise<void> {
		if (haetaan) return;
		haetaan = true;
		virhe = '';
		try {
			const q = alku ? '' : `?q=${encodeURIComponent(sana.trim())}`;
			const r = await get<{ q: string; tulokset: Tulos[] }>(`/api/livetv/recordings/${itemId}/tunnistus/haku${q}`);
			tulokset = r.tulokset;
			if (alku) sana = r.q;
		} catch (e) {
			tulokset = [];
			if (!(e instanceof ApiError && e.status === 400)) virhe = t.tallenne.virhe;
		} finally {
			haetaan = false;
		}
	}

	export async function show(): Promise<void> {
		tulokset = null;
		virhe = '';
		dialog?.showModal();
		await tick();
		dialog?.querySelector<HTMLElement>('input')?.focus();
		hae(true);
	}

	async function tee(f: () => Promise<unknown>): Promise<void> {
		if (tallentaa) return;
		tallentaa = true;
		virhe = '';
		try {
			await f();
			dialog?.close();
			onvalmis();
		} catch {
			virhe = t.tallenne.virhe;
		} finally {
			tallentaa = false;
		}
	}
	const valitse = (r: Tulos) => tee(() => put(`/api/livetv/recordings/${itemId}/tunnistus`, { tmdbId: r.tmdbId, laji: r.type }));
	const nyt = (r: Tulos) => r.tmdbId === nykyinen && (r.type === 'series') === (laji === 'tv') && (tila === 'auto' || tila === 'kasin');
	const poista = () => tee(() => del(`/api/livetv/recordings/${itemId}/tunnistus`));
</script>

<dialog class="tunnistus" bind:this={dialog} aria-labelledby="tunnistus-otsikko" data-tallenne-tunnistus>
	<header>
		<h2 id="tunnistus-otsikko">{t.tallenne.otsikko}</h2>
		<button class="icon" type="button" onclick={() => dialog?.close()} aria-label={t.tallenne.sulje}><Icon name="close" /></button>
	</header>
	<p class="muted small">{t.tallenne.ohje}</p>
	<form onsubmit={(e) => { e.preventDefault(); hae(); }}>
		<input class="input" type="search" bind:value={sana} aria-label={t.tallenne.hae} placeholder={t.tallenne.hae} maxlength="100" data-tunnistus-haku />
		<button class="btn" type="submit" disabled={haetaan || sana.trim().length < 2}>{t.tallenne.haku}</button>
	</form>
	{#if virhe}<p class="err" role="alert">{virhe}</p>{/if}
	{#if tulokset === null}
		<p class="muted">{t.app.loading}</p>
	{:else if tulokset.length === 0}
		<p class="muted" data-tunnistus-tyhja>{t.tallenne.eiTuloksia}</p>
	{:else}
		<ul>
			{#each tulokset as r (`${r.type}:${r.tmdbId}`)}
				<li data-tunnistus-tulos={r.tmdbId} data-tunnistus-tyyppi={r.type}>
					{#if r.poster}<img src={r.poster} alt="" loading="lazy" />{:else}<span class="tyhja" aria-hidden="true"><Icon name="play" /></span>{/if}
					<div class="tiedot">
						<p class="nimi"><strong>{r.title}</strong>{#if r.year}{' '}<span class="muted">· {r.year}</span>{/if}{' '}<span class="laji muted small">· {r.type === 'series' ? t.tallenne.sarja : t.tallenne.elokuva}</span></p>
						{#if r.originalTitle}<p class="muted small">{r.originalTitle}</p>{/if}
						{#if r.overview}<p class="kuvaus small">{r.overview}</p>{/if}
					</div>
					{#if nyt(r)}
						<span class="nyt muted small">{t.tallenne.nykyinen}</span>
					{:else}
						<button class="btn" type="button" disabled={tallentaa} onclick={() => valitse(r)} data-tunnistus-valitse>{t.tallenne.valitse}</button>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
	{#if tila !== 'ei'}
		<div class="ala">
			<button class="linkki" type="button" disabled={tallentaa} onclick={poista} data-tunnistus-poista>{t.tallenne.poista}</button>
		</div>
	{/if}
</dialog>

<style>
	.tunnistus {
		width: min(44rem, calc(100vw - 2rem));
		max-height: min(46rem, calc(100vh - 2rem));
		padding: 1rem 1.2rem 1.2rem;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
		color: var(--text);
	}
	.tunnistus::backdrop {
		background: rgb(0 0 0 / 0.65);
	}
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
	}
	h2 {
		margin: 0;
		font-size: 1.15rem;
	}
	.icon {
		display: grid;
		place-items: center;
		width: 2.4rem;
		height: 2.4rem;
		border: 0;
		border-radius: 50%;
		background: transparent;
		color: inherit;
		cursor: pointer;
	}
	form {
		display: flex;
		gap: 0.6rem;
		margin: 0.8rem 0;
	}
	form .input {
		flex: 1;
		min-width: 0;
	}
	ul {
		display: grid;
		gap: 0.6rem;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: grid;
		grid-template-columns: 3.6rem 1fr auto;
		gap: 0.8rem;
		align-items: center;
		padding: 0.6rem;
		border: 1px solid var(--line);
		border-radius: 10px;
	}
	img,
	.tyhja {
		width: 3.6rem;
		aspect-ratio: 2 / 3;
		border-radius: 6px;
		object-fit: cover;
		background: var(--night-2, rgb(255 255 255 / 0.06));
	}
	.tyhja {
		display: grid;
		place-items: center;
		opacity: 0.5;
	}
	.tiedot {
		min-width: 0;
	}
	.tiedot p {
		margin: 0;
	}
	.kuvaus {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		opacity: 0.85;
	}
	.small {
		font-size: 0.85rem;
	}
	.err {
		color: var(--lingon);
	}
	.ala {
		margin-top: 0.9rem;
	}
	.linkki {
		padding: 0;
		border: 0;
		background: none;
		color: var(--sun);
		font: inherit;
		text-decoration: underline;
		cursor: pointer;
	}
	@media (max-width: 30rem) {
		li {
			grid-template-columns: 3rem 1fr;
		}
		li > .btn,
		li > .nyt {
			grid-column: 1 / -1;
		}
	}
</style>
