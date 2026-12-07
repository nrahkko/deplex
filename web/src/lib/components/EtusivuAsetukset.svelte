<script lang="ts">
	import { ApiError, del, get, put } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { Channel, EtusivuResponse, EtusivuRivi, EtusivuTyyppi, GameList, HomeResponse } from '$lib/types';
	import Icon from './Icon.svelte';

	// beta.43 (päätös 7.11.2026, vikailmoitus 7.11. klo 9.44): Asetukset → Yleiset → Etusivu.
	// Profiili valitsee etusivun rivit ja niiden järjestyksen. Lista tallennetaan kokonaisuutena
	// (`PUT /api/me/etusivu`); "Palauta oletus" poistaa määrityksen (`DELETE`), jolloin ydin käyttää
	// beta.42:n järjestystä. Kaukosäädin ja näppäimistö: kaikki toiminnot ovat painikkeita.

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	type Kind = EtusivuRivi['kind'];
	// 1.3: Uutta sinulle Seuraavaksi-rivin perään.
	const KINDS: Kind[] = ['resume', 'nextup', 'uutuudet', 'sinulle', 'favorites', 'koska', 'services', 'latest', 'genre', 'random', 'unplayed', 'livetv', 'games', 'kuvat'];
	const GAME_LISTS: GameList[] = ['latest', 'favorites'];
	const TYPES: EtusivuTyyppi[] = ['movie', 'series'];

	let data = $state<EtusivuResponse | null>(null);
	let rows = $state<EtusivuRivi[]>([]);
	let dirty = $state(false);
	let busy = $state(false);
	let error = $state('');
	let genres = $state<string[]>([]);
	let channels = $state<Channel[]>([]);
	// beta.43.1 (pyyntö 7.11.: "kaikki valitut elementit eivät tulleet näkyviin"): ydin kertoo, mitkä
	// tallennetut rivit jäivät etusivulta pois (tyhjä tai virhe) → merkintä listaan ja selitys.
	let hidden = $state<NonNullable<HomeResponse['hidden']>>([]);

	// Uuden rivin valinnat.
	let newKind = $state<Kind>('genre');
	let newLibrary = $state('');
	let newGenre = $state('');
	let newType = $state<EtusivuTyyppi>('movie');
	let newChannels = $state<string[]>([]);
	let newGameList = $state<GameList>('latest');

	const profileId = $derived(session.me?.profile?.id);
	const libraries = $derived(data?.options.libraries ?? []);
	const liveTv = $derived(data?.options.liveTv ?? false);
	const maxRows = $derived(data?.options.maxRows ?? 20);
	const maxChannels = $derived(data?.options.maxChannels ?? 12);
	const games = $derived(data?.options.games ?? false);
	const photos = $derived(data?.options.photos ?? false);
	const kindsAvailable = $derived(
		KINDS.filter((k) => k !== 'livetv' || liveTv)
			.filter((k) => k !== 'latest' || libraries.length)
			.filter((k) => k !== 'games' || games)
			.filter((k) => k !== 'kuvat' || photos)
	);
	const libraryName = (id: string) => libraries.find((l) => l.id === id)?.name ?? '?';
	const channelName = (id: string) => channels.find((c) => c.id === id)?.name ?? id;

	async function loadHidden(): Promise<void> {
		try {
			hidden = (await get<HomeResponse>('/api/home')).hidden ?? [];
		} catch {
			hidden = [];
		}
	}

	/** Miksi tallennettu rivi ei näy etusivulla nyt (vain tallennettua tilaa vastaavat rivit). */
	function hiddenReason(r: EtusivuRivi): 'empty' | 'error' | null {
		if (dirty) return null;
		return hidden.find((h) => same(h.row, r))?.reason ?? null;
	}

	async function load(): Promise<void> {
		error = '';
		try {
			data = await get<EtusivuResponse>('/api/me/etusivu');
			rows = data.rows;
			dirty = false;
			loadHidden();
			if (!newLibrary && data.options.libraries[0]) newLibrary = data.options.libraries[0].id;
			get<{ genres: string[] }>('/api/genres')
				.then((g) => (genres = g.genres))
				.catch(() => (genres = []));
			if (data.options.liveTv) {
				get<{ channels: Channel[] }>('/api/livetv/channels')
					.then((r) => (channels = r.channels.filter((c) => c.works !== false)))
					.catch(() => (channels = []));
			}
		} catch (e) {
			error = e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : t.app.offline;
		}
	}

	$effect(() => {
		if (profileId) load();
	});

	function label(r: EtusivuRivi): string {
		switch (r.kind) {
			case 'latest':
				return `${t.etusivu.rows.latest}: ${libraryName(r.library)}`;
			case 'genre':
				return `${t.etusivu.rows.genre}: ${r.genre} (${t.etusivu.types[r.type]})`;
			case 'random':
				return t.etusivu.randomTitle[r.type];
			case 'unplayed':
				return t.etusivu.unplayedTitle[r.type];
			case 'livetv':
				return `${t.etusivu.rows.livetv}: ${r.channels.map(channelName).join(', ')}`;
			case 'games':
				return t.etusivu.gameLists[r.list];
			default:
				return t.etusivu.rows[r.kind];
		}
	}

	function same(a: EtusivuRivi, b: EtusivuRivi): boolean {
		return JSON.stringify(a) === JSON.stringify(b);
	}

	function move(i: number, d: -1 | 1): void {
		const j = i + d;
		if (j < 0 || j >= rows.length) return;
		const copy = [...rows];
		[copy[i], copy[j]] = [copy[j], copy[i]];
		rows = copy;
		dirty = true;
	}

	function remove(i: number): void {
		rows = rows.filter((_, k) => k !== i);
		dirty = true;
	}

	const newRow = $derived.by<EtusivuRivi | null>(() => {
		switch (newKind) {
			case 'latest':
				return newLibrary ? { kind: 'latest', library: newLibrary } : null;
			case 'genre':
				return newGenre ? { kind: 'genre', genre: newGenre, type: newType } : null;
			case 'random':
				return { kind: 'random', type: newType };
			case 'unplayed':
				return { kind: 'unplayed', type: newType };
			case 'livetv':
				return newChannels.length ? { kind: 'livetv', channels: newChannels } : null;
			case 'games':
				return { kind: 'games', list: newGameList };
			default:
				return { kind: newKind };
		}
	});
	const newExists = $derived(!!newRow && rows.some((r) => same(r, newRow)));
	const canAdd = $derived(!!newRow && !newExists && rows.length < maxRows);

	function add(): void {
		if (!newRow || !canAdd) return;
		rows = [...rows, newRow];
		dirty = true;
	}

	function toggleChannel(id: string): void {
		if (newChannels.includes(id)) newChannels = newChannels.filter((c) => c !== id);
		else if (newChannels.length < maxChannels) newChannels = [...newChannels, id];
	}

	async function save(): Promise<void> {
		busy = true;
		error = '';
		try {
			data = await put<EtusivuResponse>('/api/me/etusivu', { rows });
			rows = data.rows;
			dirty = false;
			onnotice(t.etusivu.saved);
			await loadHidden();
		} catch (e) {
			error = e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : t.etusivu.failed;
		} finally {
			busy = false;
		}
	}

	async function reset(): Promise<void> {
		busy = true;
		error = '';
		try {
			data = await del<EtusivuResponse>('/api/me/etusivu');
			rows = data.rows;
			dirty = false;
			onnotice(t.etusivu.resetDone);
			await loadHidden();
		} catch (e) {
			error = e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : t.etusivu.failed;
		} finally {
			busy = false;
		}
	}
</script>

<section aria-labelledby="etusivu" data-etusivu-asetukset>
	<h2 id="etusivu">{t.etusivu.title}</h2>
	<p class="muted small">{t.etusivu.hint}</p>
	{#if error}<p class="notice error" role="alert">{error}</p>{/if}

	{#if data}
		<p class="muted small" data-etusivu-tila>{data.custom && !dirty ? t.etusivu.custom : dirty ? t.etusivu.unsaved : t.etusivu.default}</p>

		<ol class="rows" aria-label={t.etusivu.title}>
			{#each rows as r, i (JSON.stringify(r) + i)}
				{@const why = hiddenReason(r)}
				<li data-etusivu-rivi={r.kind} data-piilossa={why ?? undefined}>
					<span class="num">{i + 1}</span>
					<span class="lbl">{label(r)}{#if why}<span class="hidden-badge">{why === 'empty' ? t.etusivu.hiddenEmpty : t.etusivu.hiddenError}</span>{/if}</span>
					<span class="ops">
						<button class="btn quiet icon" type="button" disabled={busy || i === 0} aria-label={t.etusivu.up} title={t.etusivu.up} onclick={() => move(i, -1)}>
							<Icon name="chevronUp" size="1.1em" />
						</button>
						<button class="btn quiet icon" type="button" disabled={busy || i === rows.length - 1} aria-label={t.etusivu.down} title={t.etusivu.down} onclick={() => move(i, 1)}>
							<Icon name="chevronDown" size="1.1em" />
						</button>
						<button class="btn quiet icon" type="button" disabled={busy || rows.length <= 1} aria-label={t.etusivu.remove} title={t.etusivu.remove} onclick={() => remove(i)}>
							<Icon name="close" size="1.1em" />
						</button>
					</span>
				</li>
			{/each}
		</ol>

		<p class="muted small">{t.etusivu.hiddenHint}</p>

		<fieldset data-etusivu-uusi>
			<legend>{t.etusivu.add}</legend>
			<div class="chips" role="radiogroup" aria-label={t.etusivu.rowKind}>
				{#each kindsAvailable as k (k)}
					<button type="button" role="radio" class="chip" aria-checked={newKind === k} disabled={busy} data-laji={k} onclick={() => (newKind = k)}>
						{t.etusivu.rows[k]}
					</button>
				{/each}
			</div>

			{#if newKind === 'latest'}
				<label class="field">
					<span>{t.etusivu.library}</span>
					<select class="input" bind:value={newLibrary} disabled={busy} data-kirjasto>
						{#each libraries as l (l.id)}<option value={l.id}>{l.name}</option>{/each}
					</select>
				</label>
			{/if}

			{#if newKind === 'genre' || newKind === 'random' || newKind === 'unplayed'}
				<div class="chips" role="radiogroup" aria-label={t.etusivu.type}>
					{#each TYPES as ty (ty)}
						<button type="button" role="radio" class="chip" aria-checked={newType === ty} disabled={busy} data-tyyppi={ty} onclick={() => (newType = ty)}>
							{t.etusivu.types[ty]}
						</button>
					{/each}
				</div>
			{/if}

			{#if newKind === 'genre'}
				<label class="field">
					<span>{t.etusivu.genre}</span>
					<select class="input" bind:value={newGenre} disabled={busy} data-lajityyppi>
						<option value="">{t.etusivu.chooseGenre}</option>
						{#each genres as g (g)}<option value={g}>{g}</option>{/each}
					</select>
				</label>
			{/if}

			{#if newKind === 'livetv'}
				<p class="label">{t.etusivu.channels} · {t.etusivu.channelsHint(maxChannels)}</p>
				<div class="chips" role="group" aria-label={t.etusivu.channels} data-kanavat>
					{#each channels as c (c.id)}
						<button type="button" role="checkbox" class="chip" aria-checked={newChannels.includes(c.id)} disabled={busy} data-kanava={c.id} onclick={() => toggleChannel(c.id)}>
							{c.number ? `${c.number} ` : ''}{c.name}
						</button>
					{:else}
						<p class="muted small">{t.etusivu.noChannels}</p>
					{/each}
				</div>
			{/if}

			{#if newKind === 'games'}
				<div class="chips" role="radiogroup" aria-label={t.etusivu.rows.games}>
					{#each GAME_LISTS as gl (gl)}
						<button type="button" role="radio" class="chip" aria-checked={newGameList === gl} disabled={busy} data-pelilista={gl} onclick={() => (newGameList = gl)}>
							{t.etusivu.gameLists[gl]}
						</button>
					{/each}
				</div>
				<p class="muted small">{t.etusivu.gamesHint}</p>
			{/if}

			<div class="row">
				<button class="btn" type="button" disabled={busy || !canAdd} data-lisaa onclick={add}>{t.etusivu.addButton}</button>
				{#if newExists}<span class="muted small">{t.etusivu.exists}</span>{/if}
				{#if rows.length >= maxRows}<span class="muted small">{t.etusivu.full(maxRows)}</span>{/if}
			</div>
		</fieldset>

		<div class="row">
			<button class="btn primary" type="button" disabled={busy || !dirty || !rows.length} data-tallenna onclick={save}>{t.etusivu.save}</button>
			<button class="btn quiet" type="button" disabled={busy || (!data.custom && !dirty)} data-palauta onclick={reset}>{t.etusivu.reset}</button>
		</div>
		<p class="muted small">{t.etusivu.tvNote}</p>
	{:else if !error}
		<p class="muted">{t.app.loading}…</p>
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 0.6rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	.small {
		font-size: var(--fs-s);
	}

	.label {
		margin: 0.3rem 0 0;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.rows {
		list-style: none;
		margin: 0.4rem 0 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
		max-width: 40rem;
	}

	.rows li {
		display: grid;
		grid-template-columns: 2rem 1fr auto;
		align-items: center;
		gap: 0.6rem;
		padding: 0.45rem 0.6rem;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--night-1);
	}

	.num {
		color: var(--frost);
		font-size: var(--fs-s);
		text-align: center;
	}

	.lbl {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.hidden-badge {
		margin-left: 0.6rem;
		font-size: var(--fs-xs);
		color: var(--frost);
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.1rem 0.5rem;
		white-space: nowrap;
	}

	.ops {
		display: flex;
		gap: 0.25rem;
	}

	.btn.icon {
		padding: 0.35rem 0.5rem;
		min-width: 0;
	}

	fieldset {
		border: 0;
		padding: 0;
		margin: 1.2rem 0 0;
		display: grid;
		gap: 0.7rem;
	}

	legend {
		font-weight: 600;
		margin-bottom: 0.6rem;
	}

	.field {
		display: grid;
		gap: 0.35rem;
		max-width: 24rem;
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}

	.chip {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.45rem 0.95rem;
		background: transparent;
		color: inherit;
		cursor: pointer;
		font: inherit;
	}

	.chip[aria-checked='true'] {
		background: var(--sun);
		border-color: var(--sun);
		color: var(--sun-ink);
	}

	.chip:disabled {
		opacity: 0.5;
		cursor: default;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.8rem;
	}
</style>
