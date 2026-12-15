<script lang="ts">
	// 0.36.0 (Niila 15.12.2026): linkkikorttien lisääminen ja muokkaaminen. Kortit näkyvät etusivun Palvelut-osiossa
	// ja yläpalkin sovellusvalikossa. Ympäristön (DEPLEX_MODULES) ja palveluasetusten kortit näkyvät lukittuina.
	import { onMount } from 'svelte';
	import { del, get, post, put } from '$lib/api';
	import { catalog } from '$lib/catalog.svelte';
	import { ts } from '$lib/i18n/setup';
	import Icon from './Icon.svelte';

	type Nakyvyys = 'kaikki' | 'aikuiset' | 'paaprofiili' | 'valitut';
	type Kortti = {
		id: string;
		nimi: string;
		osoite: string;
		terveys: string | null;
		kuvaus: string | null;
		kuvake: string;
		vari: string | null;
		nakyvyys: Nakyvyys;
		profiilit: string[];
		vainKoti: boolean;
		poissaViesti: string | null;
		tila: { available: boolean; checkedAt: string | null } | null;
	};
	type Lukittu = { id: string; nimi: string; osoite: string; nakyvyys: string; kind: string; available: boolean };
	type Profiili = { id: string; nimi: string; laji: string; tili: string };
	type Vastaus = { kortit: Kortti[]; lukitut: Lukittu[]; kuvakkeet: string[]; profiilit: Profiili[] };

	const k = ts.kortit;
	const VARIT = ['#e0bc68', '#7fb3d5', '#82c99a', '#e08c6a', '#c39bd3', '#f1948a', '#76d7c4', '#bdc3c7'];

	let data = $state<Vastaus | null>(null);
	let virhe = $state<string | null>(null);
	let kesken = $state(false);
	/** Muokattava kortti: `null` = ei lomaketta, `''` = uusi. */
	let muokattava = $state<string | null>(null);
	let lomake = $state(tyhja());
	let lomakeVirhe = $state<string | null>(null);
	let poistettava = $state<string | null>(null);

	function tyhja() {
		return {
			nimi: '',
			osoite: '',
			kuvaus: '',
			kuvake: 'grid',
			vari: '' as string,
			nakyvyys: 'kaikki' as Nakyvyys,
			profiilit: [] as string[],
			vainKoti: false,
			poissaViesti: '',
			terveys: ''
		};
	}

	async function lataa(): Promise<void> {
		try {
			data = await get<Vastaus>('/api/admin/linkkikortit');
			virhe = null;
		} catch {
			virhe = k.loadFailed;
		}
	}

	onMount(lataa);

	function avaa(kortti: Kortti | null): void {
		lomakeVirhe = null;
		poistettava = null;
		if (!kortti) {
			lomake = tyhja();
			muokattava = '';
			return;
		}
		lomake = {
			nimi: kortti.nimi,
			osoite: kortti.osoite,
			kuvaus: kortti.kuvaus ?? '',
			kuvake: kortti.kuvake,
			vari: kortti.vari ?? '',
			nakyvyys: kortti.nakyvyys,
			profiilit: [...kortti.profiilit],
			vainKoti: kortti.vainKoti,
			poissaViesti: kortti.poissaViesti ?? '',
			terveys: kortti.terveys ?? ''
		};
		muokattava = kortti.id;
	}

	async function tallenna(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		kesken = true;
		lomakeVirhe = null;
		const runko = {
			...lomake,
			vari: lomake.vari || null,
			kuvaus: lomake.kuvaus || null,
			terveys: lomake.terveys || null,
			poissaViesti: lomake.vainKoti ? lomake.poissaViesti || null : null
		};
		try {
			if (muokattava) await put(`/api/admin/linkkikortit/${muokattava}`, runko);
			else await post('/api/admin/linkkikortit', runko);
			muokattava = null;
			await lataa();
			await catalog.reloadModules();
		} catch (err) {
			const viesti = (err as { data?: { message?: unknown } })?.data?.message;
			lomakeVirhe = typeof viesti === 'string' ? `${k.saveFailed} (${viesti})` : k.saveFailed;
		} finally {
			kesken = false;
		}
	}

	async function poista(id: string): Promise<void> {
		kesken = true;
		try {
			await del(`/api/admin/linkkikortit/${id}`);
			poistettava = null;
			if (muokattava === id) muokattava = null;
			await lataa();
			await catalog.reloadModules();
		} catch {
			virhe = k.saveFailed;
		} finally {
			kesken = false;
		}
	}

	async function siirra(i: number, suunta: -1 | 1): Promise<void> {
		if (!data) return;
		const ids = data.kortit.map((x) => x.id);
		const j = i + suunta;
		if (j < 0 || j >= ids.length) return;
		[ids[i], ids[j]] = [ids[j], ids[i]];
		kesken = true;
		try {
			await put('/api/admin/linkkikortit/jarjestys', { ids });
			await lataa();
			await catalog.reloadModules();
		} catch {
			virhe = k.saveFailed;
		} finally {
			kesken = false;
		}
	}

	function kuka(x: { nakyvyys: string; profiilit?: string[] }): string {
		if (x.nakyvyys === 'valitut') return k.whoSelectedCount(x.profiilit?.length ?? 0);
		return k.who[x.nakyvyys] ?? x.nakyvyys;
	}

	function host(url: string): string {
		try {
			return new URL(url).host;
		} catch {
			return url;
		}
	}

	const tilit = $derived.by(() => {
		const m = new Map<string, Profiili[]>();
		for (const p of data?.profiilit ?? []) m.set(p.tili, [...(m.get(p.tili) ?? []), p]);
		return [...m.entries()];
	});

	function vaihdaProfiili(id: string, paalle: boolean): void {
		lomake.profiilit = paalle ? [...lomake.profiilit, id] : lomake.profiilit.filter((p) => p !== id);
	}
</script>

<section aria-labelledby="kortit-otsikko" class="kortit" data-testid="linkkikortit">
	<h2 id="kortit-otsikko">{k.title}</h2>
	<p class="muted">{k.lead}</p>

	{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}

	{#if data}
		{#if data.kortit.length}
			<ul class="lista">
				{#each data.kortit as kortti, i (kortti.id)}
					<li data-kortti={kortti.id}>
						<span class="kuvake" style={kortti.vari ? `--kortti-vari: ${kortti.vari}` : undefined}><Icon name={kortti.kuvake} size="1.3em" /></span>
						<span class="tiedot">
							<strong>{kortti.nimi}</strong>
							<span class="muted">{kortti.kuvaus || host(kortti.osoite)}</span>
							<span class="merkinnat">
								<span class="merkki">{kuka(kortti)}</span>
								{#if kortti.vainKoti}<span class="merkki">{k.homeOnly}</span>{/if}
								{#if kortti.terveys}
									<span class="merkki" class:ok={kortti.tila?.available} class:pois={kortti.tila && !kortti.tila.available}>
										{kortti.tila?.available ? k.reachable : kortti.tila ? k.unreachable : k.checking}
									</span>
								{/if}
							</span>
						</span>
						<span class="napit">
							<button type="button" class="btn quiet" onclick={() => siirra(i, -1)} disabled={kesken || i === 0} aria-label={k.up}>↑</button>
							<button type="button" class="btn quiet" onclick={() => siirra(i, 1)} disabled={kesken || i === data.kortit.length - 1} aria-label={k.down}>↓</button>
							<button type="button" class="btn" onclick={() => avaa(kortti)} data-kortti-muokkaa>{k.edit}</button>
							{#if poistettava === kortti.id}
								<button type="button" class="btn danger" onclick={() => poista(kortti.id)} disabled={kesken} data-kortti-vahvista>{k.confirmDelete}</button>
								<button type="button" class="btn quiet" onclick={() => (poistettava = null)}>{k.cancel}</button>
							{:else}
								<button type="button" class="btn quiet" onclick={() => (poistettava = kortti.id)} data-kortti-poista>{k.delete}</button>
							{/if}
						</span>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="muted">{k.empty}</p>
		{/if}

		{#if muokattava === null}
			<button type="button" class="btn primary" onclick={() => avaa(null)} data-kortti-uusi><Icon name="plus" />{k.add}</button>
		{:else}
			<form class="lomake" onsubmit={tallenna} data-testid="kortti-lomake">
				<h3>{muokattava ? k.editTitle : k.addTitle}</h3>
				<div class="esikatselu" aria-hidden="true">
					<span class="kuvake" style={lomake.vari ? `--kortti-vari: ${lomake.vari}` : undefined}><Icon name={lomake.kuvake} size="1.45em" /></span>
					<span class="tiedot">
						<strong>{lomake.nimi || k.namePlaceholder}</strong>
						<span class="muted">{lomake.kuvaus || host(lomake.osoite) || 'https://…'}</span>
					</span>
				</div>

				<label class="field">
					<span>{k.name}</span>
					<input class="input" bind:value={lomake.nimi} required maxlength="60" placeholder={k.namePlaceholder} data-kortti-nimi />
				</label>
				<label class="field">
					<span>{k.url}</span>
					<input class="input" type="url" bind:value={lomake.osoite} required placeholder="https://" data-kortti-osoite />
				</label>
				<label class="field">
					<span>{k.description} <small class="muted">{k.optional}</small></span>
					<input class="input" bind:value={lomake.kuvaus} maxlength="120" data-kortti-kuvaus />
				</label>

				<fieldset>
					<legend>{k.icon}</legend>
					<div class="kuvakkeet">
						{#each data.kuvakkeet as nimi (nimi)}
							<button type="button" class="kuvakevalinta" class:valittu={lomake.kuvake === nimi} aria-pressed={lomake.kuvake === nimi} aria-label={nimi} onclick={() => (lomake.kuvake = nimi)} data-kuvake={nimi}>
								<Icon name={nimi} size="1.25em" />
							</button>
						{/each}
					</div>
				</fieldset>

				<fieldset>
					<legend>{k.color}</legend>
					<div class="varit">
						<button type="button" class="vari ei" class:valittu={!lomake.vari} aria-pressed={!lomake.vari} onclick={() => (lomake.vari = '')}>{k.defaultColor}</button>
						{#each VARIT as v (v)}
							<button type="button" class="vari" class:valittu={lomake.vari === v} aria-pressed={lomake.vari === v} aria-label={v} style={`background: ${v}`} onclick={() => (lomake.vari = v)} data-vari={v}></button>
						{/each}
						<label class="oma">
							<input type="color" value={lomake.vari || '#e0bc68'} oninput={(e) => (lomake.vari = (e.currentTarget as HTMLInputElement).value)} aria-label={k.customColor} />
							{k.customColor}
						</label>
					</div>
				</fieldset>

				<fieldset>
					<legend>{k.whoTitle}</legend>
					{#each ['kaikki', 'aikuiset', 'paaprofiili', 'valitut'] as const as n (n)}
						<label class="valinta"><input type="radio" name="nakyvyys" value={n} bind:group={lomake.nakyvyys} data-nakyvyys={n} /> {k.who[n]}</label>
					{/each}
					{#if lomake.nakyvyys === 'valitut'}
						<div class="profiilit" data-testid="kortti-profiilit">
							{#each tilit as [tili, profiilit] (tili)}
								<p class="tili">{tili}</p>
								{#each profiilit as p (p.id)}
									<label class="valinta">
										<input type="checkbox" checked={lomake.profiilit.includes(p.id)} onchange={(e) => vaihdaProfiili(p.id, (e.currentTarget as HTMLInputElement).checked)} data-profiili={p.nimi} />
										{p.nimi}
										{#if p.laji === 'child'}<small class="muted">{k.child}</small>{/if}
									</label>
								{/each}
							{/each}
						</div>
					{/if}
					<p class="muted small">{k.whoNote}</p>
				</fieldset>

				<fieldset>
					<legend>{k.network}</legend>
					<label class="valinta"><input type="checkbox" bind:checked={lomake.vainKoti} data-kortti-koti /> {k.homeOnlyLong}</label>
					{#if lomake.vainKoti}
						<label class="field">
							<span>{k.awayMessage} <small class="muted">{k.optional}</small></span>
							<input class="input" bind:value={lomake.poissaViesti} maxlength="160" placeholder={k.awayPlaceholder} />
						</label>
					{/if}
					<label class="field">
						<span>{k.health} <small class="muted">{k.optional}</small></span>
						<input class="input" type="url" bind:value={lomake.terveys} placeholder="http://…" data-kortti-terveys />
						<small class="muted">{k.healthNote}</small>
					</label>
				</fieldset>

				{#if lomakeVirhe}<p class="virhe" role="alert" data-kortti-virhe>{lomakeVirhe}</p>{/if}
				<div class="napit">
					<button type="submit" class="btn primary" disabled={kesken} data-kortti-tallenna>{muokattava ? k.save : k.create}</button>
					<button type="button" class="btn quiet" onclick={() => (muokattava = null)}>{k.cancel}</button>
				</div>
			</form>
		{/if}

		{#if data.lukitut.length}
			<h3 class="lukitut-otsikko">{k.lockedTitle}</h3>
			<p class="muted small">{k.lockedNote}</p>
			<ul class="lista lukitut">
				{#each data.lukitut as l (l.id)}
					<li>
						<span class="kuvake"><Icon name="lock" size="1.1em" /></span>
						<span class="tiedot"><strong>{l.nimi}</strong><span class="muted">{host(l.osoite)} · {kuka(l)}</span></span>
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
</section>

<style>
	.kortit {
		min-width: 0;
	}
	.lista {
		list-style: none;
		padding: 0;
		margin: 0.8rem 0 1rem;
		display: grid;
		gap: 0.5rem;
	}
	.lista li,
	.esikatselu {
		display: grid;
		grid-template-columns: auto 1fr auto;
		gap: 0.8rem;
		align-items: center;
		padding: 0.7rem 0.9rem;
		border: 1px solid var(--line);
		border-radius: 12px;
	}
	.esikatselu {
		grid-template-columns: auto 1fr;
		margin-bottom: 1rem;
		max-width: 22rem;
	}
	.kuvake {
		display: grid;
		place-items: center;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 50%;
		color: var(--kortti-vari, var(--sun));
		background: color-mix(in oklab, var(--kortti-vari, var(--sun)) 16%, transparent);
	}
	.tiedot {
		display: grid;
		min-width: 0;
	}
	.tiedot > * {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.merkinnat {
		display: flex;
		flex-wrap: wrap;
		gap: 0.3rem;
		margin-top: 0.25rem;
		white-space: normal;
	}
	.merkki {
		font-size: 0.78rem;
		padding: 0.05rem 0.5rem;
		border-radius: 999px;
		border: 1px solid var(--line);
	}
	.merkki.ok {
		border-color: color-mix(in oklab, #82c99a 60%, transparent);
	}
	.merkki.pois {
		border-color: var(--danger, #e66);
	}
	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.35rem;
		justify-content: flex-end;
	}
	.lomake {
		display: grid;
		gap: 0.9rem;
		max-width: 40rem;
		min-width: 0;
		padding: 1rem;
		border: 1px solid var(--line);
		border-radius: 14px;
	}
	fieldset {
		/* fieldsetin oletus min-width: min-content leventäisi kuvakeruudukon yli puhelimen näytön */
		min-width: 0;
		border: 0;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.45rem;
	}
	legend {
		font-weight: 600;
		margin-bottom: 0.35rem;
	}
	.kuvakkeet {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(2.4rem, 1fr));
		min-width: 0;
		gap: 0.35rem;
		max-width: 26rem;
	}
	.kuvakevalinta {
		display: grid;
		place-items: center;
		height: 2.6rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: none;
		color: inherit;
		cursor: pointer;
	}
	.kuvakevalinta.valittu {
		outline: 2px solid var(--sun);
		outline-offset: 1px;
	}
	.varit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.45rem;
		align-items: center;
	}
	.vari {
		width: 2rem;
		height: 2rem;
		border-radius: 50%;
		border: 2px solid transparent;
		cursor: pointer;
	}
	.vari.ei {
		width: auto;
		padding: 0 0.7rem;
		border-radius: 999px;
		border: 1px solid var(--line);
		background: none;
		color: inherit;
	}
	.vari.valittu {
		outline: 2px solid var(--fg, #fff);
		outline-offset: 2px;
	}
	.oma {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		font-size: 0.9rem;
	}
	.valinta {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.profiilit {
		padding-left: 1.6rem;
		display: grid;
		gap: 0.3rem;
	}
	.tili {
		margin: 0.4rem 0 0;
		font-size: 0.85rem;
		opacity: 0.75;
	}
	.small {
		font-size: 0.85rem;
	}
	.virhe {
		color: var(--danger, #e66);
	}
	.lukitut-otsikko {
		margin-top: 1.6rem;
	}
	.lukitut li {
		grid-template-columns: auto 1fr;
		opacity: 0.8;
	}
	@media (max-width: 640px) {
		.lista li {
			grid-template-columns: auto 1fr;
		}
		.lista li .napit {
			grid-column: 1 / -1;
			justify-content: flex-start;
		}
	}
</style>
