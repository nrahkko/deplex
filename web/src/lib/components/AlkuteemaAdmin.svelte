<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, del, get, patch, postBlob, post, put } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// beta.48 (päätös 7.11.2026, suunnitelma osa 4; P-SKRIPTI A): Ylläpito → Alkuteemat. Ylläpitäjä valitsee
	// oletuksen aikuisille ja lapsille, lataa omia videoita (MP4: H.264 + AAC, enintään 30 s ja 50 Mt) ja
	// kirjoittaa tiedotekortteja. Ulkoisia mainosskriptejä ei ole (C ja D hylätty).

	type Kohde = 'kaikki' | 'aikuiset' | 'lapset';
	type Video = {
		id: string;
		nimi: string;
		kohde: Kohde;
		aktiivinen: boolean;
		kesto: number;
		koko: number | null;
		leveys: number | null;
		korkeus: number | null;
		aani: boolean | null;
		url: string;
		luotu: string | null;
	};
	type Kortti = {
		id: string;
		nimi: string;
		teksti: string;
		kohde: Kohde;
		aktiivinen: boolean;
		alkaa: string | null;
		paattyy: string | null;
		kesto: number;
	};
	type Tila = {
		omatVideot: boolean;
		oletus: { aikuiset: string; lapset: string };
		valmis: { url: string; kesto: number };
		videot: Video[];
		kortit: Kortti[];
		rajat: { koko: number; kesto: number; videoita: number; kortteja: number };
	};

	const KOHTEET: Kohde[] = ['kaikki', 'aikuiset', 'lapset'];
	const KESTOT = [4, 6, 8, 10, 15];

	let { onnotice }: { onnotice?: (text: string) => void } = $props();
	let data = $state<Tila | null>(null);
	let failed = $state(false);
	let busy = $state(false);
	let virhe = $state('');
	let esikatselu = $state<string | null>(null);

	// Videon lataus
	let tiedosto = $state<File | null>(null);
	let videoNimi = $state('');
	let videoKohde = $state<Kohde>('kaikki');
	let tiedostoKentta = $state<HTMLInputElement>();

	// Kortin lomake (uusi tai muokattava)
	type Lomake = { id: string | null; otsikko: string; teksti: string; kohde: Kohde; alkaa: string; paattyy: string; kesto: number; aktiivinen: boolean };
	const tyhja = (): Lomake => ({ id: null, otsikko: '', teksti: '', kohde: 'kaikki', alkaa: '', paattyy: '', kesto: 6, aktiivinen: true });
	let lomake = $state<Lomake | null>(null);

	async function load(): Promise<void> {
		try {
			data = await get<Tila>('/api/admin/alkuteemat');
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
	});

	function viesti(e: unknown): string {
		if (e instanceof ApiError && typeof e.data?.message === 'string') return e.data.message;
		if (e instanceof ApiError && e.status === 413) return t.alkuteemaAdmin.tooLarge;
		return t.alkuteemaAdmin.failed;
	}

	async function tee(fn: () => Promise<Tila>, done: string): Promise<boolean> {
		busy = true;
		virhe = '';
		try {
			data = await fn();
			onnotice?.(done);
			return true;
		} catch (e) {
			virhe = viesti(e);
			return false;
		} finally {
			busy = false;
		}
	}

	function valinnat(lapsille: boolean): { arvo: string; nimi: string }[] {
		const v = [
			{ arvo: 'pois', nimi: t.alkuteema.off },
			{ arvo: 'valmis', nimi: t.alkuteema.builtin }
		];
		const sopivat = (data?.videot ?? []).filter((x) => x.aktiivinen && x.kohde !== (lapsille ? 'aikuiset' : 'lapset'));
		if (sopivat.length) {
			v.push({ arvo: 'satunnainen', nimi: t.alkuteema.random });
			for (const x of sopivat) v.push({ arvo: `video:${x.id}`, nimi: x.nimi });
		}
		return v;
	}

	function asetaOletus(kenelle: 'aikuiset' | 'lapset', arvo: string): void {
		if (!data) return;
		const o = { ...data.oletus, [kenelle]: arvo };
		tee(() => put<Tila>('/api/admin/alkuteemat/oletus', o), t.alkuteemaAdmin.saved);
	}

	function valitseTiedosto(e: Event): void {
		const f = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
		tiedosto = f;
		virhe = '';
		if (f && !videoNimi) videoNimi = f.name.replace(/\.[^.]+$/, '').slice(0, 80);
		if (f && data && f.size > data.rajat.koko) virhe = t.alkuteemaAdmin.tooLarge;
	}

	async function lataa(): Promise<void> {
		if (!tiedosto || !videoNimi.trim()) return;
		const q = new URLSearchParams({ nimi: videoNimi.trim(), kohde: videoKohde });
		const ok = await tee(() => postBlob<Tila>(`/api/admin/alkuteemat/videot?${q}`, tiedosto!), t.alkuteemaAdmin.uploaded);
		if (ok) {
			tiedosto = null;
			videoNimi = '';
			videoKohde = 'kaikki';
			if (tiedostoKentta) tiedostoKentta.value = '';
		}
	}

	function muutaVideo(v: Video, m: Partial<Pick<Video, 'nimi' | 'kohde' | 'aktiivinen'>>): void {
		tee(() => patch<Tila>(`/api/admin/alkuteemat/videot/${v.id}`, m), t.alkuteemaAdmin.saved);
	}

	function poistaVideo(v: Video): void {
		if (!confirm(t.alkuteemaAdmin.confirmDelete(v.nimi))) return;
		if (esikatselu === v.url) esikatselu = null;
		tee(() => del<Tila>(`/api/admin/alkuteemat/videot/${v.id}`), t.alkuteemaAdmin.deleted);
	}

	// datetime-local ↔ ISO (paikallinen aika)
	function paikallinen(iso: string | null): string {
		if (!iso) return '';
		const d = new Date(iso);
		const p = (n: number) => String(n).padStart(2, '0');
		return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
	}
	function iso(paikallinenAika: string): string | null {
		return paikallinenAika ? new Date(paikallinenAika).toISOString() : null;
	}

	function muokkaa(k: Kortti): void {
		lomake = { id: k.id, otsikko: k.nimi, teksti: k.teksti, kohde: k.kohde, alkaa: paikallinen(k.alkaa), paattyy: paikallinen(k.paattyy), kesto: k.kesto, aktiivinen: k.aktiivinen };
	}

	async function tallennaKortti(): Promise<void> {
		if (!lomake || !lomake.otsikko.trim()) return;
		const runko = {
			otsikko: lomake.otsikko.trim(),
			teksti: lomake.teksti,
			kohde: lomake.kohde,
			alkaa: iso(lomake.alkaa),
			paattyy: iso(lomake.paattyy),
			kesto: lomake.kesto,
			aktiivinen: lomake.aktiivinen
		};
		const id = lomake.id;
		const ok = await tee(
			() => (id ? put<Tila>(`/api/admin/alkuteemat/kortit/${id}`, runko) : post<Tila>('/api/admin/alkuteemat/kortit', runko)),
			t.alkuteemaAdmin.saved
		);
		if (ok) lomake = null;
	}

	function poistaKortti(k: Kortti): void {
		if (!confirm(t.alkuteemaAdmin.confirmDelete(k.nimi))) return;
		tee(() => del<Tila>(`/api/admin/alkuteemat/kortit/${k.id}`), t.alkuteemaAdmin.deleted);
	}

	function aika(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '';
	}

	function voimassa(k: Kortti): string {
		if (!k.alkaa && !k.paattyy) return t.alkuteemaAdmin.always;
		return `${aika(k.alkaa) || '…'} – ${aika(k.paattyy) || '…'}`;
	}

	function mt(tavua: number | null): string {
		return tavua == null ? '' : `${(tavua / 1024 / 1024).toLocaleString(dateLocale, { maximumFractionDigits: 1 })} Mt`;
	}

	function sekunnit(s: number): string {
		return `${s.toLocaleString(dateLocale, { maximumFractionDigits: 1 })} s`;
	}
</script>

<section aria-labelledby="alkuteemat" data-alkuteema-admin>
	<h2 id="alkuteemat">{t.alkuteemaAdmin.title}</h2>
	<p class="muted">{t.alkuteemaAdmin.intro}</p>
	{#if virhe}<p class="notice error" role="alert" data-alkuteema-virhe>{virhe}</p>{/if}

	{#if failed}
		<p class="notice error">{t.alkuteemaAdmin.failed}</p>
	{:else if data}
		<div class="oletukset">
			{#each [['aikuiset', t.alkuteemaAdmin.adults], ['lapset', t.alkuteemaAdmin.children]] as [kenelle, nimi] (kenelle)}
				<label class="field">
					<span>{nimi}</span>
					<select class="input" disabled={busy} value={data.oletus[kenelle as 'aikuiset' | 'lapset']} data-alkuteema-oletus={kenelle}
						onchange={(e) => asetaOletus(kenelle as 'aikuiset' | 'lapset', (e.currentTarget as HTMLSelectElement).value)}>
						{#each valinnat(kenelle === 'lapset') as v (v.arvo)}<option value={v.arvo}>{v.nimi}</option>{/each}
					</select>
				</label>
			{/each}
		</div>
		<p class="muted small">{t.alkuteemaAdmin.defaultHint}</p>
		<div class="row">
			<button class="btn quiet" type="button" data-esikatsele="valmis"
				onclick={() => (esikatselu = esikatselu === data!.valmis.url ? null : data!.valmis.url)}>{t.alkuteemaAdmin.previewBuiltin}</button>
		</div>
		{#if esikatselu}
			<!-- svelte-ignore a11y_media_has_caption -->
			<video class="esikatselu" src={esikatselu} controls autoplay playsinline data-esikatselu-video></video>
		{/if}

		<h3>{t.alkuteemaAdmin.videos}</h3>
		{#if !data.omatVideot}
			<p class="muted" data-omat-pois>{t.alkuteemaAdmin.videosOff}</p>
		{:else}
			{#if data.videot.length === 0}
				<p class="muted">{t.alkuteemaAdmin.noVideos}</p>
			{:else}
				<ul class="lista">
					{#each data.videot as v (v.id)}
						<li data-alkuteema-video={v.id}>
							<div>
								<strong>{v.nimi}</strong><br />
								<span class="muted small">
									{sekunnit(v.kesto)} · {v.leveys}×{v.korkeus} · {mt(v.koko)}{#if v.aani === false} · {t.alkuteemaAdmin.silent}{/if}
								</span>
							</div>
							<div class="toimet">
								<select class="input pieni" disabled={busy} value={v.kohde} aria-label={t.alkuteemaAdmin.audience}
									onchange={(e) => muutaVideo(v, { kohde: (e.currentTarget as HTMLSelectElement).value as Kohde })}>
									{#each KOHTEET as k (k)}<option value={k}>{t.alkuteemaAdmin.audiences[k]}</option>{/each}
								</select>
								<label class="check">
									<input type="checkbox" checked={v.aktiivinen} disabled={busy}
										onchange={(e) => muutaVideo(v, { aktiivinen: (e.currentTarget as HTMLInputElement).checked })} />
									{t.alkuteemaAdmin.active}
								</label>
								<button class="btn quiet" type="button" onclick={() => (esikatselu = esikatselu === v.url ? null : v.url)}>{t.alkuteemaAdmin.preview}</button>
								<button class="btn quiet" type="button" disabled={busy} data-poista-video onclick={() => poistaVideo(v)}>{t.alkuteemaAdmin.delete}</button>
							</div>
						</li>
					{/each}
				</ul>
			{/if}
			{#if data.videot.length < data.rajat.videoita}
				<div class="lataus" data-alkuteema-lataus>
					<label class="field">
						<span>{t.alkuteemaAdmin.file}</span>
						<input class="input" type="file" accept="video/mp4,.mp4" bind:this={tiedostoKentta} disabled={busy} onchange={valitseTiedosto} data-alkuteema-tiedosto />
					</label>
					<label class="field">
						<span>{t.alkuteemaAdmin.name}</span>
						<input class="input" type="text" maxlength="80" bind:value={videoNimi} disabled={busy} data-alkuteema-nimi />
					</label>
					<label class="field">
						<span>{t.alkuteemaAdmin.audience}</span>
						<select class="input" bind:value={videoKohde} disabled={busy}>
							{#each KOHTEET as k (k)}<option value={k}>{t.alkuteemaAdmin.audiences[k]}</option>{/each}
						</select>
					</label>
					<div class="row">
						<button class="btn primary" type="button" disabled={busy || !tiedosto || !videoNimi.trim()} onclick={lataa} data-alkuteema-lataa>
							{busy && tiedosto ? t.alkuteemaAdmin.uploading : t.alkuteemaAdmin.upload}
						</button>
					</div>
					<p class="muted small">{t.alkuteemaAdmin.fileHint}</p>
				</div>
			{/if}
		{/if}

		<h3>{t.alkuteemaAdmin.cards}</h3>
		<p class="muted small">{t.alkuteemaAdmin.cardsHint}</p>
		{#if data.kortit.length}
			<ul class="lista">
				{#each data.kortit as k (k.id)}
					<li data-alkuteema-kortti={k.id}>
						<div>
							<strong>{k.nimi}</strong>{#if !k.aktiivinen} <span class="muted">({t.alkuteemaAdmin.inactive})</span>{/if}<br />
							<span class="muted small">{voimassa(k)} · {t.alkuteemaAdmin.audiences[k.kohde]} · {sekunnit(k.kesto)}</span>
						</div>
						<div class="toimet">
							<button class="btn quiet" type="button" disabled={busy} onclick={() => muokkaa(k)}>{t.alkuteemaAdmin.edit}</button>
							<button class="btn quiet" type="button" disabled={busy} data-poista-kortti onclick={() => poistaKortti(k)}>{t.alkuteemaAdmin.delete}</button>
						</div>
					</li>
				{/each}
			</ul>
		{/if}
		{#if lomake}
			<form class="lomake" data-kortti-lomake onsubmit={(e) => { e.preventDefault(); tallennaKortti(); }}>
				<label class="field">
					<span>{t.alkuteemaAdmin.cardTitle}</span>
					<input class="input" type="text" maxlength="80" required bind:value={lomake.otsikko} data-kortti-otsikko />
				</label>
				<label class="field">
					<span>{t.alkuteemaAdmin.cardText}</span>
					<textarea class="input" rows="3" maxlength="500" bind:value={lomake.teksti} data-kortti-teksti></textarea>
				</label>
				<div class="kentat">
					<label class="field">
						<span>{t.alkuteemaAdmin.from}</span>
						<input class="input" type="datetime-local" bind:value={lomake.alkaa} data-kortti-alkaa />
					</label>
					<label class="field">
						<span>{t.alkuteemaAdmin.to}</span>
						<input class="input" type="datetime-local" bind:value={lomake.paattyy} data-kortti-paattyy />
					</label>
					<label class="field">
						<span>{t.alkuteemaAdmin.audience}</span>
						<select class="input" bind:value={lomake.kohde} data-kortti-kohde>
							{#each KOHTEET as k (k)}<option value={k}>{t.alkuteemaAdmin.audiences[k]}</option>{/each}
						</select>
					</label>
					<label class="field">
						<span>{t.alkuteemaAdmin.duration}</span>
						<select class="input" bind:value={lomake.kesto}>
							{#each KESTOT as s (s)}<option value={s}>{sekunnit(s)}</option>{/each}
						</select>
					</label>
				</div>
				<label class="check">
					<input type="checkbox" bind:checked={lomake.aktiivinen} />
					{t.alkuteemaAdmin.active}
				</label>
				<div class="row">
					<button class="btn primary" type="submit" disabled={busy || !lomake.otsikko.trim()} data-kortti-tallenna>{t.alkuteemaAdmin.save}</button>
					<button class="btn quiet" type="button" onclick={() => (lomake = null)}>{t.alkuteemaAdmin.cancel}</button>
				</div>
			</form>
		{:else if data.kortit.length < data.rajat.kortteja}
			<div class="row">
				<button class="btn" type="button" disabled={busy} onclick={() => (lomake = tyhja())} data-uusi-kortti>{t.alkuteemaAdmin.newCard}</button>
			</div>
		{/if}
	{:else}
		<p class="muted">{t.app.loading}</p>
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

	h3 {
		font-size: var(--fs-m);
		margin-top: 0.8rem;
	}

	.small {
		font-size: var(--fs-s);
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.oletukset,
	.kentat {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(13rem, 1fr));
		gap: 0.8rem;
		max-width: 46rem;
	}

	.field {
		display: grid;
		gap: 0.35rem;
		min-width: 0;
	}

	.field span {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.check {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		white-space: nowrap;
	}

	.esikatselu {
		width: min(36rem, 100%);
		aspect-ratio: 16 / 9;
		border-radius: 10px;
		background: #000;
	}

	.lista {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.8rem;
	}

	.lista li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		flex-wrap: wrap;
		padding: 0.7rem 0.9rem;
		border: 1px solid var(--line);
		border-radius: 10px;
	}

	.toimet {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.5rem;
	}

	.pieni {
		width: auto;
	}

	.lataus,
	.lomake {
		display: grid;
		gap: 0.8rem;
		max-width: 46rem;
		padding: 1rem;
		border: 1px dashed var(--line);
		border-radius: 12px;
	}

	/* Puhelimessa tiedostokenttä ja osion lapset eivät saa leventää sivua. */
	section > *,
	.lataus > *,
	.lomake > * {
		min-width: 0;
	}

	input[type='file'] {
		width: 100%;
		min-width: 0;
		max-width: 100%;
		overflow: hidden;
		font-size: var(--fs-s);
	}

	textarea.input {
		resize: vertical;
		font: inherit;
	}
</style>
