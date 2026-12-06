<script lang="ts">
	import { tick } from 'svelte';
	import { ApiError, get, post } from '$lib/api';
	import { t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	// 1.1 (päätös 3.12.2026): kirjaston elokuvan tai sarjan tunnistuksen korjaus. Haku käyttää Jellyfinin omaa
	// tunnistusta; valinta vaihtaa tiedot ja kuvat kaikille, ja korjauksen voi perua kohteen sivulla.

	type Tulos = {
		nimi: string;
		vuosi: number | null;
		kuvaus: string | null;
		kuva: string | null;
		tunnisteet: Record<string, string>;
		nykyinen: boolean;
		lahde: string | null;
	};

	let { itemId, laji, onkaynnissa }: { itemId: string; laji: 'movie' | 'series'; onkaynnissa: () => void } = $props();

	let dialog = $state<HTMLDialogElement>();
	let sana = $state('');
	let vuosi = $state('');
	let tulokset = $state<Tulos[] | null>(null);
	let haetaan = $state(false);
	let tallentaa = $state(false);
	let virhe = $state('');
	let valittu = $state<Tulos | null>(null);

	const nimiVuosi = (r: Tulos): string => (r.vuosi ? `${r.nimi} (${r.vuosi})` : r.nimi);

	async function hae(alku = false): Promise<void> {
		if (haetaan) return;
		haetaan = true;
		virhe = '';
		valittu = null;
		try {
			const q = new URLSearchParams();
			if (!alku) {
				q.set('q', sana.trim());
				const y = Number.parseInt(vuosi, 10);
				if (y >= 1870 && y <= 2100) q.set('vuosi', String(y));
			}
			const qs = q.toString();
			const r = await get<{ q: string; vuosi: number | null; tulokset: Tulos[] }>(`/api/items/${itemId}/tunnistus/haku${qs ? `?${qs}` : ''}`);
			tulokset = r.tulokset;
			if (alku) {
				sana = r.q;
				vuosi = r.vuosi ? String(r.vuosi) : '';
			}
		} catch (e) {
			tulokset = [];
			if (!(e instanceof ApiError && e.status === 400)) virhe = t.tunnistus.hakuVirhe;
		} finally {
			haetaan = false;
		}
	}

	export async function show(): Promise<void> {
		tulokset = null;
		virhe = '';
		valittu = null;
		dialog?.showModal();
		await tick();
		dialog?.querySelector<HTMLElement>('input')?.focus();
		hae(true);
	}

	async function vaihda(): Promise<void> {
		const r = valittu;
		if (!r || tallentaa) return;
		tallentaa = true;
		virhe = '';
		try {
			await post(`/api/items/${itemId}/tunnistus`, { tunnisteet: r.tunnisteet, nimi: r.nimi, vuosi: r.vuosi });
			dialog?.close();
			onkaynnissa();
		} catch (e) {
			virhe = e instanceof ApiError && e.status === 409 ? t.tunnistus.jo : t.tunnistus.tallennusVirhe;
		} finally {
			tallentaa = false;
		}
	}
</script>

<dialog class="tunnistus" bind:this={dialog} aria-labelledby="korjaus-otsikko" data-tunnistus-korjaus>
	<header>
		<h2 id="korjaus-otsikko">{laji === 'series' ? t.tunnistus.otsikkoSarja : t.tunnistus.otsikkoElokuva}</h2>
		<button class="icon" type="button" onclick={() => dialog?.close()} aria-label={t.tunnistus.sulje}><Icon name="close" /></button>
	</header>
	{#if valittu}
		<div class="vahvistus" data-tunnistus-vahvistus>
			<p><strong>{t.tunnistus.vahvista(nimiVuosi(valittu))}</strong></p>
			<p class="muted small">{t.tunnistus.vahvistaOhje}</p>
			{#if virhe}<p class="err" role="alert">{virhe}</p>{/if}
			<div class="napit">
				<button class="btn primary" type="button" disabled={tallentaa} onclick={vaihda} data-tunnistus-vaihda>{t.tunnistus.vaihda}</button>
				<button class="btn" type="button" disabled={tallentaa} onclick={() => (valittu = null)}>{t.tunnistus.takaisin}</button>
			</div>
		</div>
	{:else}
		<p class="muted small">{t.tunnistus.ohje}</p>
		<form
			onsubmit={(e) => {
				e.preventDefault();
				hae();
			}}
		>
			<input class="input nimi" type="search" bind:value={sana} aria-label={t.tunnistus.hae} placeholder={t.tunnistus.hae} maxlength="100" data-tunnistus-haku />
			<input class="input vuosi" type="text" inputmode="numeric" bind:value={vuosi} aria-label={t.tunnistus.vuosi} placeholder={t.tunnistus.vuosi} maxlength="4" data-tunnistus-vuosi />
			<button class="btn" type="submit" disabled={haetaan || sana.trim().length < 2}>{t.tunnistus.haku}</button>
		</form>
		<p class="muted small vinkki">{t.tunnistus.vinkki}</p>
		{#if virhe}<p class="err" role="alert">{virhe}</p>{/if}
		{#if tulokset === null || haetaan}
			<p class="muted">{t.app.loading}</p>
		{:else if tulokset.length === 0}
			<p class="muted" data-tunnistus-tyhja>{t.tunnistus.eiTuloksia}</p>
		{:else}
			<ul>
				{#each tulokset as r (Object.entries(r.tunnisteet).join())}
					<li data-tunnistus-tulos={r.tunnisteet.Tmdb ?? r.tunnisteet.Imdb ?? r.tunnisteet.Tvdb}>
						{#if r.kuva}<img src={r.kuva} alt="" loading="lazy" />{:else}<span class="tyhja" aria-hidden="true"><Icon name="play" /></span>{/if}
						<div class="tiedot">
							<p class="nimi"><strong>{r.nimi}</strong>{#if r.vuosi}{' '}<span class="muted">· {r.vuosi}</span>{/if}</p>
							{#if r.kuvaus}<p class="kuvaus small">{r.kuvaus}</p>{/if}
						</div>
						{#if r.nykyinen}
							<span class="nyt muted small">{t.tunnistus.nykyinen}</span>
						{:else}
							<button class="btn" type="button" onclick={() => (valittu = r)} data-tunnistus-valitse>{t.tunnistus.valitse}</button>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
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
		margin: 0.8rem 0 0.3rem;
	}
	form .nimi {
		flex: 1;
		min-width: 0;
	}
	form .vuosi {
		width: 5.5rem;
	}
	.vinkki {
		margin: 0 0 0.8rem;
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
	.vahvistus {
		margin-top: 0.8rem;
	}
	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		margin-top: 1rem;
	}
	@media (max-width: 30rem) {
		form {
			flex-wrap: wrap;
		}
		form .nimi {
			flex-basis: 100%;
		}
		li {
			grid-template-columns: 3rem 1fr;
		}
		li > .btn,
		li > .nyt {
			grid-column: 1 / -1;
		}
	}
</style>
