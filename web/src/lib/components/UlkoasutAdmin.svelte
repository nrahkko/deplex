<script lang="ts">
	// 0.37.0: ulkoasut ylläpidossa — pakotus kaikille, lisätyt ulkoasupaketit, lisäys ja poisto.
	import { onMount } from 'svelte';
	import { del, get, post, put } from '$lib/api';
	import { locale, t } from '$lib/i18n';
	import { ts } from '$lib/i18n/setup';
	import { session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';
	import { SISAANRAKENNETUT, teksti, type UlkoasuManifest } from '$lib/ulkoasu.svelte';

	type Vastaus = {
		forced: string | null;
		builtin: string[];
		custom: UlkoasuManifest[];
		usage: Record<string, number>;
		limits: { files: number; fileBytes: number; totalBytes: number; cssBytes: number };
	};

	const k = $derived(ts.ulkoasut);
	const OHJE = 'https://github.com/nrahkko/deplex/blob/main/docs/skins.md';

	let data = $state<Vastaus | null>(null);
	let virhe = $state('');
	let ilmoitus = $state('');
	let kesken = $state(false);
	let poistettava = $state<string | null>(null);
	let valitut = $state<File[]>([]);
	let kansioInput = $state<HTMLInputElement>();
	let tiedostoInput = $state<HTMLInputElement>();

	async function lataa(): Promise<void> {
		try {
			data = await get<Vastaus>('/api/admin/ulkoasut');
		} catch {
			virhe = k.loadFailed;
		}
	}

	async function paivitaIstunto(): Promise<void> {
		try {
			session.set(await get<Me>('/api/me'));
		} catch {
			/* seuraava sivunlataus korjaa */
		}
	}

	function viesti(e: unknown): string {
		const m = (e as { data?: { message?: unknown } })?.data?.message;
		return typeof m === 'string' ? `${k.saveFailed} (${m})` : k.saveFailed;
	}

	async function pakota(id: string | null): Promise<void> {
		kesken = true;
		virhe = '';
		try {
			await put('/api/admin/ulkoasut/pakotus', { id });
			await Promise.all([lataa(), paivitaIstunto()]);
		} catch (e) {
			virhe = viesti(e);
		} finally {
			kesken = false;
		}
	}

	async function poista(id: string): Promise<void> {
		kesken = true;
		virhe = '';
		try {
			await del(`/api/admin/ulkoasut/${id}`);
			poistettava = null;
			await Promise.all([lataa(), paivitaIstunto()]);
		} catch (e) {
			virhe = viesti(e);
		} finally {
			kesken = false;
		}
	}

	function base64(buf: ArrayBuffer): string {
		const b = new Uint8Array(buf);
		let s = '';
		for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
		return btoa(s);
	}

	function valitse(lista: FileList | null): void {
		valitut = lista ? [...lista] : [];
		ilmoitus = '';
		virhe = '';
	}

	async function asenna(): Promise<void> {
		virhe = '';
		ilmoitus = '';
		const mf = valitut.find((f) => f.name.toLowerCase() === 'manifest.json');
		if (!mf) {
			virhe = k.noManifest;
			return;
		}
		let manifest: unknown;
		try {
			manifest = JSON.parse(await mf.text());
		} catch {
			virhe = k.badManifest;
			return;
		}
		kesken = true;
		try {
			const tiedostot = await Promise.all(
				valitut.filter((f) => f !== mf && !f.name.startsWith('.')).map(async (f) => ({ nimi: f.name.toLowerCase(), data: base64(await f.arrayBuffer()) }))
			);
			const m = await post<UlkoasuManifest>('/api/admin/ulkoasut', { manifest, tiedostot });
			ilmoitus = k.installed(teksti(m.nimi, locale) || m.id);
			valitut = [];
			if (kansioInput) kansioInput.value = '';
			if (tiedostoInput) tiedostoInput.value = '';
			await Promise.all([lataa(), paivitaIstunto()]);
		} catch (e) {
			virhe = viesti(e);
		} finally {
			kesken = false;
		}
	}

	function nimi(id: string): string {
		const oma = data?.custom.find((m) => m.id === id);
		return oma ? teksti(oma.nimi, locale) || id : (t.settings.skins[id] ?? id);
	}

	const vaihtoehdot = $derived([...SISAANRAKENNETUT.map((m) => m.id), ...(data?.custom.map((m) => m.id) ?? [])]);

	onMount(lataa);
</script>

<section aria-labelledby="ulkoasut-otsikko" class="ulkoasut-admin" data-testid="ulkoasut-admin">
	<h2 id="ulkoasut-otsikko">{k.title}</h2>
	<p class="muted">{k.lead}</p>

	{#if virhe}<p class="virhe" role="alert" data-ulkoasu-virhe>{virhe}</p>{/if}
	{#if ilmoitus}<p class="ok" role="status" data-ulkoasu-ilmoitus>{ilmoitus}</p>{/if}

	{#if data}
		<fieldset>
			<legend>{k.forceTitle}</legend>
			<label class="valinta">
				<input type="radio" name="ulkoasu-pakotus" checked={!data.forced} disabled={kesken} onchange={() => pakota(null)} data-pakotus="" />
				<span>{k.forceNone}</span>
			</label>
			{#each vaihtoehdot as id (id)}
				<label class="valinta">
					<input type="radio" name="ulkoasu-pakotus" checked={data.forced === id} disabled={kesken} onchange={() => pakota(id)} data-pakotus={id} />
					<span>{nimi(id)}</span>
					<small class="muted">{k.usage(data.usage[id] ?? 0)}</small>
				</label>
			{/each}
			<p class="muted small">{k.forceNote}</p>
		</fieldset>

		<h3>{k.customTitle}</h3>
		{#if data.custom.length}
			<ul class="lista">
				{#each data.custom as m (m.id)}
					<li data-ulkoasu-paketti={m.id}>
						<span class="naytto" style:--u-tausta={m.varit.tausta ?? '#070c16'} style:--u-korostus={m.varit.korostus ?? '#e0bc68'} aria-hidden="true"></span>
						<span class="tiedot">
							<strong>{teksti(m.nimi, locale)}</strong>
							<span class="muted small">
								{m.id}{m.versio ? ` · ${m.versio}` : ''}{m.tekija ? ` · ${k.by(teksti(m.tekija, locale))}` : ''} · {k.files((m.tiedostot?.length ?? 0) + 1)} · {k.usage(data.usage[m.id] ?? 0)}
							</span>
							{#if m.kuvaus}<span class="small">{teksti(m.kuvaus, locale)}</span>{/if}
						</span>
						<span class="napit">
							{#if poistettava === m.id}
								<button type="button" class="btn danger" disabled={kesken} onclick={() => poista(m.id)} data-ulkoasu-vahvista>{k.confirmDelete}</button>
								<button type="button" class="btn quiet" onclick={() => (poistettava = null)}>{k.cancel}</button>
							{:else}
								<button type="button" class="btn quiet" disabled={kesken} onclick={() => (poistettava = m.id)} data-ulkoasu-poista>{k.delete}</button>
							{/if}
						</span>
						{#if poistettava === m.id}<p class="muted small leveys">{k.deleteNote}</p>{/if}
					</li>
				{/each}
			</ul>
		{:else}
			<p class="muted">{k.customEmpty}</p>
		{/if}

		<h3>{k.installTitle}</h3>
		<p class="muted small">{k.installLead}</p>
		<div class="valitsimet">
			<label class="btn">
				{k.chooseFolder}
				<input bind:this={kansioInput} type="file" webkitdirectory multiple hidden onchange={(e) => valitse(e.currentTarget.files)} data-ulkoasu-kansio />
			</label>
			<label class="btn">
				{k.chooseFiles}
				<input
					bind:this={tiedostoInput}
					type="file"
					multiple
					accept=".json,.css,.png,.jpg,.jpeg,.webp,.woff2"
					hidden
					onchange={(e) => valitse(e.currentTarget.files)}
					data-ulkoasu-tiedostot
				/>
			</label>
			{#if valitut.length}
				<span class="muted small" data-ulkoasu-valitut>{valitut.map((f) => f.name).join(', ')}</span>
			{/if}
		</div>
		<p><button type="button" class="btn primary" disabled={kesken || !valitut.length} onclick={asenna} data-ulkoasu-asenna>{k.install}</button></p>
		<p class="small"><a href={OHJE} target="_blank" rel="noopener noreferrer">{k.guide}</a></p>
	{/if}
</section>

<style>
	.ulkoasut-admin {
		display: grid;
		gap: 0.9rem;
		min-width: 0;
	}

	h3 {
		margin-top: 0.8rem;
		font-size: var(--fs-l);
	}

	fieldset {
		min-width: 0;
		display: grid;
		gap: 0.4rem;
		border: 1px solid var(--line);
		border-radius: 12px;
		padding: 0.9rem 1rem;
	}

	legend {
		font-weight: 600;
		padding: 0 0.3rem;
	}

	.valinta {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		flex-wrap: wrap;
		cursor: pointer;
	}

	.lista {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.6rem;
	}

	.lista li {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: 0.8rem;
		padding: 0.7rem 0.9rem;
		border: 1px solid var(--line);
		border-radius: 12px;
		min-width: 0;
	}

	.naytto {
		width: 2.6rem;
		height: 2.6rem;
		border-radius: 8px;
		background: linear-gradient(135deg, var(--u-tausta) 55%, var(--u-korostus) 55%);
		border: 1px solid var(--line);
	}

	.tiedot {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	.napit {
		display: flex;
		gap: 0.4rem;
		flex-wrap: wrap;
		justify-content: flex-end;
	}

	.leveys {
		grid-column: 1 / -1;
		margin: 0;
	}

	.valitsimet {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem;
	}

	.valitsimet label {
		cursor: pointer;
	}

	.virhe {
		color: var(--lingon);
	}

	.ok {
		color: var(--lichen);
	}

	@media (max-width: 560px) {
		.lista li {
			grid-template-columns: auto 1fr;
		}

		.napit {
			grid-column: 1 / -1;
			justify-content: flex-start;
		}
	}
</style>
