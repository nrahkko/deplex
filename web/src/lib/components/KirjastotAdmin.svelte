<script lang="ts">
	// 0.9.0: Ylläpito → Kirjastot. Kirjastojen lisäys, nimeäminen, kansiot, poisto ja kuka näkee.
	import { onMount } from 'svelte';
	import { api, ApiError } from '$lib/api';
	import { tk } from '$lib/i18n/kirjastot';
	import { login, session } from '$lib/session.svelte';
	import YksityinenPin from './YksityinenPin.svelte';

	type Library = {
		id: string;
		name: string;
		type: string | null;
		paths: string[];
		source: 'env' | 'deplex' | 'jellyfin' | 'recordings';
		shared: boolean;
		private: boolean;
		refreshStatus: string | null;
	};
	type Root = { path: string; used: boolean };
	type ProfileRow = {
		id: string;
		name: string;
		kind: 'owner' | 'adult' | 'child';
		color: string;
		account: string;
		accountName: string;
		adminOwner: boolean;
		all: boolean;
		sees: string[];
	};
	type Data = { engineReady: boolean; libraries: Library[]; roots: Root[]; profiles: ProfileRow[] };
	type Browse = { path: string; parent: string | null; files: number; folders: { name: string; path: string }[] };

	let { onnotice }: { onnotice?: (text: string) => void } = $props();

	let data = $state<Data | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);

	// Muokkaus: null = ei auki, 'uusi' = uusi kirjasto, muuten kirjaston tunniste.
	let editing = $state<string | null>(null);
	let fName = $state('');
	let fType = $state('movies');
	let fPaths = $state<string[]>([]);
	let fAll = $state(false);
	let fPrivate = $state(false);
	let initialPrivate = false;
	let pinSet = $state<boolean | null>(null);
	let pinDialog = $state<YksityinenPin>();
	let desired = $state<Record<string, boolean>>({});
	let initial: Record<string, boolean> = {};
	let initialAll = false;
	let touched = $state<Set<string>>(new Set());
	let browse = $state<Browse | null>(null);
	let browsing = $state(false);

	const TYPES = ['movies', 'tvshows', 'music', 'homevideos'];

	async function load() {
		try {
			data = await api<Data>('GET', '/api/admin/kirjastot');
			api<{ pinSet: boolean }>('GET', '/api/yksityinen').then((r) => (pinSet = r.pinSet)).catch(() => (pinSet = null));
		} catch (e) {
			fail(e);
		}
	}
	onMount(load);

	function fail(e: unknown) {
		if (e instanceof ApiError) {
			if (e.code === 'reauth_required') {
				login(location.pathname + location.search, true);
				return;
			}
			const msg = e.data && typeof e.data.message === 'string' ? e.data.message : '';
			error = tk.errors[msg] ?? `${tk.errors.generic}${msg ? ` (${msg})` : ` (${e.code})`}`;
		} else error = tk.errors.network;
	}

	const current = $derived(data?.libraries.find((l) => l.id === editing) ?? null);
	const accounts = $derived.by(() => {
		const out: { id: string; name: string; rows: ProfileRow[] }[] = [];
		for (const p of data?.profiles ?? []) {
			let a = out.find((x) => x.id === p.account);
			if (!a) out.push((a = { id: p.account, name: p.accountName, rows: [] }));
			a.rows.push(p);
		}
		return out;
	});

	/** Seuraako profiili "Kaikki jaetut kirjastot" -valintaa (ei omaa listaa). */
	function followsAll(p: ProfileRow): boolean {
		return !fPrivate && p.all && p.kind !== 'child' && !p.adminOwner;
	}

	/** Rivi lukittu: ylläpitäjä näkee tavallisen kirjaston aina; yksityistä ei lapselle. */
	function rowLocked(p: ProfileRow): boolean {
		return fPrivate ? p.kind === 'child' : p.adminOwner;
	}

	function setPrivate(on: boolean) {
		fPrivate = on;
		const d: Record<string, boolean> = {};
		const t = new Set<string>();
		for (const p of data?.profiles ?? []) {
			if (on) {
				// Yksityiseksi: vain oma pääprofiili, muut valitaan erikseen.
				d[p.id] = p.id === session.me?.ownerId;
				if (p.kind !== 'child') t.add(p.id);
			} else d[p.id] = initial[p.id] || p.adminOwner;
		}
		desired = d;
		touched = on ? t : new Set();
	}

	function open(lib: Library | null) {
		error = null;
		browse = null;
		browsing = false;
		touched = new Set();
		if (lib) {
			editing = lib.id;
			fName = lib.name;
			fType = lib.type ?? 'movies';
			fPaths = [...lib.paths];
			fAll = lib.shared;
			fPrivate = lib.private;
		} else {
			editing = 'uusi';
			fName = '';
			fType = 'movies';
			fPaths = [];
			fAll = false;
			fPrivate = false;
		}
		initialAll = fAll;
		initialPrivate = fPrivate;
		const d: Record<string, boolean> = {};
		for (const p of data?.profiles ?? []) d[p.id] = lib?.private ? p.sees.includes(lib.id) : p.adminOwner || (lib ? p.sees.includes(lib.id) : false);
		desired = d;
		initial = { ...d };
	}

	function close() {
		editing = null;
		browse = null;
		browsing = false;
	}

	function setAll(on: boolean) {
		fAll = on;
		const d = { ...desired };
		for (const p of data?.profiles ?? []) if (followsAll(p) && !touched.has(p.id)) d[p.id] = on;
		desired = d;
	}

	function setProfile(p: ProfileRow, on: boolean) {
		desired = { ...desired, [p.id]: on };
		touched = new Set([...touched, p.id]);
	}

	/** Tilin pääprofiili (muu kuin ylläpitäjä) ei näe kirjastoa: tilin muut profiilit eivät voi nähdä sitä. */
	function capped(p: ProfileRow): boolean {
		if (fPrivate || p.kind === 'owner') return false;
		const owner = data?.profiles.find((x) => x.account === p.account && x.kind === 'owner');
		return !!owner && !owner.adminOwner && !desired[owner.id];
	}

	function usedBy(path: string): string | null {
		for (const l of data?.libraries ?? []) {
			if (l.id === editing) continue;
			if (l.paths.some((x) => x === path || path.startsWith(`${x}/`) || x.startsWith(`${path}/`))) return l.name;
		}
		return null;
	}

	async function browseTo(path: string) {
		browsing = true;
		try {
			browse = await api<Browse>('GET', `/api/admin/kirjastot/kansiot?polku=${encodeURIComponent(path)}`);
		} catch (e) {
			fail(e);
		}
	}

	function choose(path: string) {
		if (!fPaths.includes(path)) fPaths = [...fPaths, path];
		browse = null;
		browsing = false;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!data || !editing) return;
		if (!fPaths.length) {
			error = tk.noFolders;
			return;
		}
		busy = true;
		error = null;
		try {
			let id: string | null = editing === 'uusi' ? null : editing;
			if (editing === 'uusi') {
				const r = await api<{ id: string | null }>('POST', '/api/admin/kirjastot', { name: fName, type: fType, paths: fPaths });
				id = r.id;
			} else if (current && current.source !== 'env') {
				const changed = fName.trim() !== current.name || fPaths.join('\n') !== current.paths.join('\n');
				if (changed) {
					const r = await api<{ id: string | null }>('PUT', `/api/admin/kirjastot/${encodeURIComponent(current.id)}`, { name: fName, paths: fPaths });
					id = r.id ?? id;
				}
			}
			const profiilit: Record<string, boolean> = {};
			for (const pid of touched) if (desired[pid] !== initial[pid]) profiilit[pid] = desired[pid];
			const allChanged = !fPrivate && fAll !== initialAll;
			const privateChanged = fPrivate !== initialPrivate;
			if (id && (allChanged || privateChanged || Object.keys(profiilit).length)) {
				await api('PUT', `/api/admin/kirjastot/${encodeURIComponent(id)}/nakyvyys`, {
					kaikille: allChanged ? fAll : undefined,
					yksityinen: privateChanged ? fPrivate : undefined,
					profiilit
				});
			}
			onnotice?.(editing === 'uusi' ? tk.created : tk.saved);
			close();
			await load();
		} catch (err) {
			fail(err);
			await load();
		} finally {
			busy = false;
		}
	}

	async function remove(lib: Library) {
		if (!confirm(tk.deleteConfirm(lib.name))) return;
		busy = true;
		error = null;
		try {
			await api('DELETE', `/api/admin/kirjastot/${encodeURIComponent(lib.id)}`);
			onnotice?.(tk.removed);
			close();
			await load();
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}

	function typeName(t: string | null): string {
		return tk.types[t ?? 'other'] ?? tk.types.other;
	}
</script>

<section aria-labelledby="kirjastot" data-kirjastot>
	<h2 id="kirjastot">{tk.title}</h2>
	<p class="muted">{tk.intro}</p>
	{#if error}<p class="notice error" role="alert" data-kirjasto-virhe>{error}</p>{/if}

	{#if data && !data.engineReady}
		<p class="muted">{tk.engineWait}</p>
	{:else if data}
		<ul class="list">
			{#each data.libraries as lib (lib.id)}
				<li data-kirjasto={lib.name}>
					<div class="head">
						<p class="pname">
							<strong>{lib.name}</strong> · {typeName(lib.type)}<br />
							<span class="muted small">
								{tk.pathCount(lib.paths.length)}: {lib.paths.join(', ')}
								{#if lib.refreshStatus === 'Active'} · {tk.scanning}{/if}
							</span><br />
							<span class="muted small">
								{#if lib.source === 'env'}{tk.locked}{:else if lib.source === 'recordings'}{tk.recordings}{:else if lib.source === 'jellyfin'}{tk.external} · {/if}
								{#if lib.private}{tk.privateBadge}{:else if lib.source !== 'env' && lib.source !== 'recordings'}{lib.shared ? tk.sharedAll : tk.sharedSome}{/if}
							</span>
						</p>
						{#if editing !== lib.id && lib.source !== 'recordings'}
							<div class="row">
								<button class="btn quiet" type="button" disabled={busy} onclick={() => open(lib)} data-muokkaa-kirjasto>{tk.edit}</button>
								{#if lib.source !== 'env'}
									<button class="btn quiet danger" type="button" disabled={busy} onclick={() => remove(lib)} data-poista-kirjasto>{tk.remove}</button>
								{/if}
							</div>
						{/if}
					</div>
					{#if editing === lib.id}{@render editor()}{/if}
				</li>
			{/each}
		</ul>
		{#if editing === 'uusi'}
			<div class="panel">{@render editor()}</div>
		{:else}
			<div class="row"><button class="btn primary" type="button" disabled={busy} onclick={() => open(null)} data-lisaa-kirjasto>{tk.add}</button></div>
		{/if}
		{#if !data.roots.some((r) => r.path !== '/media' && r.used)}<p class="muted small">{tk.extraHint}</p>{/if}
	{/if}
</section>

<YksityinenPin bind:this={pinDialog} rajapinta="/api/yksityinen" paluu="/yllapito?osio=kirjastot" ondone={() => (pinSet = true)} />

{#snippet editor()}
	{@const locked = current?.source === 'env'}
	<form class="form" onsubmit={save} data-kirjasto-lomake>
		<label class="field"><span>{tk.name}</span><input class="input" type="text" required maxlength="60" bind:value={fName} disabled={locked} data-kirjasto-nimi /></label>
		<label class="field">
			<span>{tk.type}</span>
			<select class="input" bind:value={fType} disabled={editing !== 'uusi'} data-kirjasto-tyyppi>
				{#each TYPES as ty (ty)}<option value={ty}>{tk.types[ty]}</option>{/each}
				{#if !TYPES.includes(fType)}<option value={fType}>{typeName(fType)}</option>{/if}
			</select>
		</label>
		{#if editing !== 'uusi'}<p class="muted small">{tk.typeFixed}</p>{/if}
		{#if fType === 'homevideos'}<p class="muted small">{tk.homevideosHint}</p>{/if}

		<fieldset>
			<legend>{tk.folders}</legend>
			<ul class="paths">
				{#each fPaths as p (p)}
					<li data-kirjasto-kansio={p}>
						<code>{p}</code>
						{#if !locked}<button class="btn quiet" type="button" aria-label={tk.removeFolder} onclick={() => (fPaths = fPaths.filter((x) => x !== p))}>×</button>{/if}
					</li>
				{/each}
			</ul>
			{#if !locked}
				{#if !browsing}
					<button class="btn" type="button" onclick={() => { browsing = true; browse = null; }} data-lisaa-kansio>{tk.addFolder}</button>
				{:else}
					<div class="browse" data-kansioselain>
						<p class="muted small">{tk.browseTitle}</p>
						<div class="row">
							{#each data?.roots.filter((r) => r.used) ?? [] as r (r.path)}
								<button class="btn quiet" type="button" onclick={() => browseTo(r.path)} data-juuri={r.path}>{tk.root(r.path)}</button>
							{/each}
						</div>
						{#if browse}
							<p class="where"><code>{browse.path}</code>{#if browse.files} · <span class="muted small">{tk.filesHere(browse.files)}</span>{/if}</p>
							<div class="row">
								{#if browse.parent}<button class="btn quiet" type="button" onclick={() => browseTo(browse!.parent!)}>{tk.up}</button>{/if}
								{#if browse.path !== '/media'}
									{@const u = usedBy(browse.path)}
									<button class="btn" type="button" disabled={!!u || fPaths.includes(browse.path)} onclick={() => choose(browse!.path)} data-valitse-tama>{tk.chooseThis}</button>
								{/if}
							</div>
							{#if browse.folders.length === 0}
								<p class="muted small">{tk.noSubfolders}</p>
							{:else}
								<ul class="sub">
									{#each browse.folders as f (f.path)}
										{@const u = usedBy(f.path)}
										<li data-alikansio={f.path}>
											<button class="link" type="button" onclick={() => browseTo(f.path)}>{f.name}</button>
											{#if u}<span class="muted small">{tk.inUse(u)}</span>
											{:else if !fPaths.includes(f.path)}<button class="btn quiet" type="button" onclick={() => choose(f.path)} data-valitse-kansio>{tk.chooseThis}</button>{/if}
										</li>
									{/each}
								</ul>
							{/if}
						{/if}
						<button class="btn quiet" type="button" onclick={() => { browsing = false; browse = null; }}>{tk.cancel}</button>
					</div>
				{/if}
			{/if}
		</fieldset>

		{#if !locked && fType !== 'music'}
			<label class="check"><input type="checkbox" checked={fPrivate} onchange={(e) => setPrivate(e.currentTarget.checked)} data-yksityinen-kirjasto /> {tk.private}</label>
			{#if fPrivate}
				<p class="muted small">{tk.privateHint}</p>
				{#if pinSet === false}
					<p class="notice" data-yksityinen-pin-puuttuu>{tk.privatePinMissing}
						<button class="btn quiet" type="button" onclick={() => pinDialog?.open('aseta')}>{tk.setPrivatePin}</button></p>
				{:else if pinSet}
					<p class="muted small">{tk.privatePinOk}</p>
				{/if}
			{/if}
		{/if}

		<fieldset data-kuka-nakee>
			<legend>{fPrivate ? tk.privateWho : tk.whoSees}</legend>
			{#if !fPrivate}
				{#if editing === 'uusi' || !current?.shared}<p class="muted small">{tk.whoSeesHint}</p>{/if}
				<label class="check"><input type="checkbox" checked={fAll} onchange={(e) => setAll(e.currentTarget.checked)} data-kaikille /> {tk.allRow}</label>
			{/if}
			{#each accounts as a (a.id)}
				<p class="account">{a.name}</p>
				{#each a.rows as p (p.id)}
					{@const cap = capped(p)}
					{@const lukko = rowLocked(p)}
					<label class="check" class:dim={lukko || cap}>
						<input type="checkbox" checked={!cap && desired[p.id] && !(fPrivate && p.kind === 'child')} disabled={lukko || cap} onchange={(e) => setProfile(p, e.currentTarget.checked)} data-nakee={p.name} />
						<span class="dot" style:background={p.color}></span>
						{p.name}
						<span class="muted small">
							{#if p.adminOwner && !fPrivate}· {tk.adminOwner}{:else if p.kind === 'owner'}· {tk.owner}{:else if p.kind === 'child'}· {tk.child}{/if}
							{#if cap}· {tk.capped}{/if}
						</span>
					</label>
				{/each}
			{/each}
		</fieldset>

		<div class="row">
			<button class="btn primary" type="submit" disabled={busy} data-tallenna-kirjasto>{editing === 'uusi' ? tk.create : tk.save}</button>
			<button class="btn quiet" type="button" disabled={busy} onclick={close}>{tk.cancel}</button>
		</div>
	</form>
{/snippet}

<style>
	.list {
		list-style: none;
		padding: 0;
		margin: 0 0 1rem;
		display: grid;
		gap: 0.5rem;
	}
	.list > li {
		padding: 0.6rem 0.8rem;
		border: 1px solid color-mix(in oklab, var(--mist) 20%, transparent);
		border-radius: 0.7rem;
	}
	.head {
		display: flex;
		gap: 0.8rem;
		align-items: center;
		justify-content: space-between;
	}
	.pname {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.panel {
		border: 1px solid color-mix(in oklab, var(--mist) 30%, transparent);
		border-radius: 0.8rem;
		padding: 0.9rem 1rem;
		margin-bottom: 1rem;
	}
	.form {
		display: grid;
		gap: 0.8rem;
		max-width: 34rem;
		margin-top: 0.8rem;
	}
	fieldset {
		border: 1px solid color-mix(in oklab, var(--mist) 20%, transparent);
		border-radius: 0.7rem;
		padding: 0.6rem 0.8rem;
		display: grid;
		gap: 0.45rem;
	}
	.row {
		display: flex;
		gap: 0.6rem;
		flex-wrap: wrap;
		align-items: center;
	}
	.check {
		display: flex;
		gap: 0.5rem;
		align-items: center;
	}
	.dim {
		opacity: 0.7;
	}
	.dot {
		width: 0.7rem;
		height: 0.7rem;
		border-radius: 50%;
		flex: none;
	}
	.account {
		margin: 0.4rem 0 0;
		font-weight: 600;
	}
	.paths,
	.sub {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.3rem;
	}
	.paths li,
	.sub li {
		display: flex;
		gap: 0.5rem;
		align-items: center;
		justify-content: space-between;
	}
	.paths code,
	.where code {
		overflow-wrap: anywhere;
		font-size: var(--fs-s);
	}
	.browse {
		display: grid;
		gap: 0.5rem;
		padding: 0.5rem;
		border-radius: 0.6rem;
		background: color-mix(in oklab, var(--mist) 8%, transparent);
	}
	.sub {
		max-height: 18rem;
		overflow: auto;
	}
	.link {
		background: none;
		border: 0;
		padding: 0.2rem 0;
		color: inherit;
		text-decoration: underline;
		cursor: pointer;
		text-align: left;
	}
	.where {
		margin: 0;
	}
	.small {
		font-size: var(--fs-s);
	}
</style>
