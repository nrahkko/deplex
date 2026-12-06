<script lang="ts" module>
	import type { GamesMode, Rating } from '$lib/types';

	export interface ProfileInput {
		name: string;
		kind?: 'adult' | 'child';
		avatarColor: string;
		maxRating: Rating | null;
		allowedLibraries: string[];
		/** Suora TV: null = profiilityypin oletus (lapsille pois, muille päällä). */
		liveTv: boolean | null;
		/** beta.44: lapsiprofiilin pelirivit; vain lapsille ja kun Pelit-palvelu on kytketty. */
		games?: GamesMode;
	}
</script>

<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { t } from '$lib/i18n';
	import { livetv } from '$lib/livetv.svelte';
	import { session } from '$lib/session.svelte';
	import type { Library, Profile } from '$lib/types';
	import Avatar from './Avatar.svelte';
	import AvatarUpload from './AvatarUpload.svelte';
	import YksityisyysAsetukset from './YksityisyysAsetukset.svelte';

	// Profiilin luonti ja muokkaus. Tallennus, PIN ja poisto tulevat sivulta,
	// koska ne vaativat pääprofiilin tuoreen PIN-koodin.
	let {
		profile,
		libraries,
		save,
		setAvatar,
		remove,
		setPin,
		clearPin,
		vartioitu,
		onnotice,
		onclose
	}: {
		profile: Profile | null;
		libraries: Library[];
		save: (input: ProfileInput) => Promise<string | null>;
		/** Profiilikuva (vain olemassa olevalle profiilille): kuva tai null = poisto. */
		setAvatar?: (blob: Blob | null) => Promise<string | null>;
		remove?: () => Promise<string | null>;
		setPin?: () => void;
		clearPin?: () => Promise<string | null>;
		/** 1.4: lapsiprofiilin yksityisyysasetukset (pääprofiilin tuore PIN). */
		vartioitu?: (fn: () => Promise<unknown>) => Promise<string | null>;
		onnotice?: (text: string) => void;
		onclose: () => void;
	} = $props();

	const COLORS = ['#e0bc68', '#ef6577', '#9ccbb5', '#5b8def', '#b48ce8', '#f08a4b', '#6fc3df', '#d9d2c5'];
	const RATINGS: Rating[] = ['S', '7', '12', '16', '18'];

	const isOwner = $derived(profile?.kind === 'owner');
	let dialog = $state<HTMLDialogElement>();
	// Lomake alkaa profiilin nykyisistä arvoista; muokkain avataan aina uutena.
	const initial = untrack(() => profile);
	let name = $state(initial?.name ?? '');
	let kind = $state<'adult' | 'child'>(initial?.kind === 'child' ? 'child' : 'adult');
	let color = $state(initial?.avatarColor ?? COLORS[3]);
	let rating = $state<Rating | ''>(initial?.maxRating ?? '');
	let allLibraries = $state((initial?.allowedLibraries.length ?? 0) === 0 && initial?.kind !== 'child');
	// 0.9.0: 'none' = aikuinen ilman yhtään kirjastoa (tyhjä lista tarkoittaa kaikkia jaettuja).
	let selected = $state<string[]>((initial?.allowedLibraries ?? []).filter((x) => x !== 'none'));
	// Suora TV: lapselle vain erikseen sallittuna (päätös 19.10.2026), muille oletuksena päällä.
	let liveTv = $state(initial ? (initial.kind === 'child' ? initial.liveTv === true : initial.liveTv !== false) : true);
	// Pelit: lapselle oletuksena ikärajan mukaan (beta.44).
	let games = $state<GamesMode>(initial?.games ?? 'age');
	const GAME_MODES: GamesMode[] = ['age', 'yes', 'no'];
	let error = $state('');
	let busy = $state(false);
	let confirmDelete = $state(false);
	let musicPreselected = false;
	let lastKind: 'adult' | 'child' | null = null;

	onMount(() => dialog?.showModal());

	$effect(() => {
		// Lapsiprofiilin oletusikäraja K-7, eikä "kaikki kirjastot" -valintaa.
		if (kind === 'child') {
			if (rating === '') rating = '7';
			allLibraries = false;
			if (!initial && lastKind !== 'child') liveTv = false;
			// Musiikki kuuluu kaikille profiileille (päätös 19.10.2026): uudelle lapselle valmiiksi valittuna.
			if (!initial && !musicPreselected) {
				musicPreselected = true;
				const music = untrack(() => libraries.filter((l) => l.type === 'music').map((l) => l.id));
				selected = [...new Set([...untrack(() => selected), ...music])];
			}
		} else if (!initial && lastKind === 'child') {
			liveTv = true;
		}
		lastKind = kind;
	});

	function toggleLibrary(libId: string, on: boolean): void {
		selected = on ? [...new Set([...selected, libId])] : selected.filter((x) => x !== libId);
	}

	async function submit(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (!name.trim()) {
			error = t.settings.name;
			return;
		}
		busy = true;
		error = '';
		const problem = await save({
			name: name.trim(),
			kind: profile ? undefined : kind,
			avatarColor: color,
			maxRating: isOwner ? null : rating === '' ? null : rating,
			allowedLibraries: isOwner || allLibraries
				? []
				: kind === 'child'
					? selected.filter((id) => libraries.find((l) => l.id === id)?.type !== 'homevideos')
					: selected.length
						? selected
						: ['none'],
			// Tallennetaan vain poikkeama oletuksesta: lapselle sallittu tai aikuiselta pois.
			liveTv: isOwner ? null : kind === 'child' ? (liveTv ? true : null) : liveTv ? null : false,
			...(kind === 'child' && session.games ? { games } : {})
		});
		busy = false;
		if (problem) error = problem;
		else dialog?.close();
	}

	async function doRemove(): Promise<void> {
		if (!remove) return;
		busy = true;
		const problem = await remove();
		busy = false;
		if (problem) error = problem;
		else dialog?.close();
	}

	async function doClearPin(): Promise<void> {
		if (!clearPin) return;
		busy = true;
		const problem = await clearPin();
		busy = false;
		if (problem) error = problem;
	}
</script>

<dialog bind:this={dialog} {onclose} aria-labelledby="muokkain-otsikko">
	<form onsubmit={submit}>
		<header>
			<Avatar name={name || '?'} {color} image={profile?.avatar} size="3.2rem" />
			<h2 id="muokkain-otsikko">{profile ? profile.name : t.settings.addProfile}</h2>
		</header>

		<label class="field">
			<span>{t.settings.name}</span>
			<input class="input" bind:value={name} maxlength="40" required autocomplete="off" />
		</label>

		{#if !profile}
			<fieldset>
				<legend>{t.settings.kind}</legend>
				<div class="choices">
					{#each ['adult', 'child'] as const as k (k)}
						<label class="choice">
							<input type="radio" name="kind" value={k} bind:group={kind} />
							<span>{t.settings.kinds[k]}</span>
						</label>
					{/each}
				</div>
			</fieldset>
		{/if}

		<fieldset>
			<legend>{t.settings.color}</legend>
			<div class="swatches">
				{#each COLORS as c (c)}
					<label class="swatch" style:--c={c}>
						<input type="radio" name="color" value={c} bind:group={color} aria-label={c} />
					</label>
				{/each}
			</div>
		</fieldset>

		{#if profile && setAvatar}
			<fieldset>
				<legend>{t.settings.avatar}</legend>
				<AvatarUpload image={profile.avatar} upload={setAvatar} />
			</fieldset>
		{/if}

		{#if !isOwner}
			<label class="field">
				<span>{t.settings.rating}</span>
				<select class="input" bind:value={rating}>
					{#if kind !== 'child'}<option value="">{t.settings.ratings.none}</option>{/if}
					{#each RATINGS as r (r)}
						<option value={r}>{t.settings.ratings[r]}</option>
					{/each}
				</select>
			</label>

			<fieldset>
				<legend>{t.settings.libraries}</legend>
				{#if kind === 'child'}<p class="hint">{t.settings.childLibrariesHint}</p>{/if}
				<div class="libs">
					{#if kind !== 'child'}
						<label class="choice">
							<input type="checkbox" bind:checked={allLibraries} />
							<span>{t.settings.allLibraries}</span>
						</label>
					{/if}
					{#each libraries.filter((l) => kind !== 'child' || l.type !== 'homevideos') as lib (lib.id)}
						<label class="choice" class:dim={allLibraries}>
							<input
								type="checkbox"
								disabled={allLibraries}
								checked={allLibraries || selected.includes(lib.id)}
								onchange={(e) => toggleLibrary(lib.id, e.currentTarget.checked)}
							/>
							<span>{lib.name}</span>
						</label>
					{/each}
				</div>
			</fieldset>

			{#if livetv.enabled}
				<fieldset>
					<legend>{t.settings.liveTv}</legend>
					{#if kind === 'child'}<p class="hint">{t.settings.liveTvChildHint}</p>{/if}
					<div class="libs">
						<label class="choice">
							<input type="checkbox" bind:checked={liveTv} />
							<span>{kind === 'child' ? t.settings.liveTvChild : t.settings.liveTvAdult}</span>
						</label>
					</div>
				</fieldset>
			{/if}

			{#if kind === 'child' && session.games}
				<fieldset data-pelitila>
					<legend>{t.settings.games}</legend>
					<p class="hint">{t.settings.gamesHint}</p>
					<div class="choices">
						{#each GAME_MODES as m (m)}
							<label class="choice">
								<input type="radio" name="games" value={m} bind:group={games} />
								<span>{t.settings.gamesModes[m]}</span>
							</label>
						{/each}
					</div>
				</fieldset>
			{/if}

			{#if profile && profile.kind === 'child' && vartioitu}
				<!-- 1.4: lapsiprofiilin suositukset ja yksityisyys; muutos tallentuu heti (ei Tallenna-painiketta). -->
				<fieldset data-lapsen-yksityisyys>
					<legend>{t.asetukset.osiot.yksityisyys}</legend>
					<YksityisyysAsetukset lapsi={{ id: profile.id, name: profile.name }} {vartioitu} {onnotice} />
				</fieldset>
			{/if}

			{#if profile}
				<div class="pin">
					<p><span class="label">{t.settings.profilePin}</span> {profile.hasPin ? t.picker.withPin : t.settings.noPin}</p>
					<div class="row">
						<button class="btn" type="button" onclick={setPin} disabled={busy}>{t.settings.setPin}</button>
						{#if profile.hasPin}
							<button class="btn quiet" type="button" onclick={doClearPin} disabled={busy}>{t.settings.removePin}</button>
						{/if}
					</div>
				</div>
			{/if}
		{/if}

		{#if error}<p class="notice error" role="alert">{error}</p>{/if}

		<div class="actions">
			{#if profile && !isOwner && remove}
				{#if confirmDelete}
					<p class="confirm">{t.settings.deleteConfirm(profile.name)}</p>
					<button class="btn danger" type="button" onclick={doRemove} disabled={busy}>{t.settings.delete}</button>
					<button class="btn quiet" type="button" onclick={() => (confirmDelete = false)}>{t.settings.cancel}</button>
				{:else}
					<button class="btn danger" type="button" onclick={() => (confirmDelete = true)}>{t.settings.delete}</button>
				{/if}
			{/if}
			<span class="spacer"></span>
			{#if !confirmDelete}
				<button class="btn quiet" type="button" onclick={() => dialog?.close()}>{t.settings.cancel}</button>
				<button class="btn primary" type="submit" disabled={busy}>{t.settings.save}</button>
			{/if}
		</div>
	</form>
</dialog>

<style>
	dialog {
		width: min(36rem, calc(100vw - 2rem));
		max-height: calc(100dvh - 2rem);
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 0;
		box-shadow: var(--shadow);
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}

	form {
		display: grid;
		gap: 1.3rem;
		padding: 1.6rem 1.7rem 1.4rem;
	}

	header {
		display: flex;
		align-items: center;
		gap: 1rem;
	}

	h2 {
		font-size: var(--fs-xl);
	}

	fieldset {
		border: 0;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.5rem;
	}

	legend {
		color: var(--frost);
		font-size: var(--fs-s);
		margin-bottom: 0.4rem;
		padding: 0;
	}

	.choices,
	.libs {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem 1.4rem;
	}

	.libs {
		display: grid;
		gap: 0.45rem;
	}

	.choice {
		display: inline-flex;
		align-items: center;
		gap: 0.6rem;
		min-height: 2.4rem;
		cursor: pointer;
	}

	.choice input {
		width: 1.2rem;
		height: 1.2rem;
		accent-color: var(--sun);
	}

	.choice.dim {
		color: var(--mist);
	}

	.swatches {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.swatch {
		position: relative;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 50%;
		background: var(--c);
		cursor: pointer;
		box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.2);
	}

	.swatch input {
		position: absolute;
		inset: 0;
		opacity: 0;
		margin: 0;
		cursor: pointer;
	}

	.swatch:has(input:checked) {
		outline: 2px solid var(--snow);
		outline-offset: 3px;
	}

	.swatch:has(input:focus-visible) {
		outline: var(--focus);
		outline-offset: 3px;
	}

	.hint {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.pin {
		display: grid;
		gap: 0.6rem;
		padding-top: 0.4rem;
		border-top: 1px solid var(--line);
	}

	.label {
		color: var(--frost);
		margin-right: 0.4rem;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.6rem;
		padding-top: 0.6rem;
	}

	.spacer {
		flex: 1;
	}

	.confirm {
		flex-basis: 100%;
		color: var(--snow);
	}
</style>
