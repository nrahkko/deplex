<script lang="ts">
	import { onMount } from 'svelte';
	import { del, get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// beta.33 (päätös 2.11.2026): Asetukset → Liitännäiset = Mediaan kytketyt palvelut (Kuvat, Pilvi, Pelit,
	// Toiveet/Seerr, Matrix, telkkarit, osoitepalvelu, TV-sovelluksen jakelu). Tila, ei muokkausta.

	type Moduuli = {
		id: string;
		label: string;
		url: string;
		visibility: 'kaikki' | 'paaprofiili';
		available: boolean;
		homeOnly: boolean;
		kind: string;
		hasKey: boolean;
		keyRejected: boolean;
		checkedAt: string | null;
	};
	type Telkkari = {
		id: string;
		name: string;
		address: string;
		access: { all: boolean; admins: boolean; groups: string[] };
		status: { reachable: boolean; error: string | null; app: { name: string | null } | null };
	};
	type Tila = {
		modules: Moduuli[];
		seerr: { configured: boolean; reachable?: boolean; version?: string | null; publicUrl?: string | null };
		romm?: { configured: boolean; reachable?: boolean; games?: number | null; error?: string | null };
		matrix: { configured: boolean; reachable?: boolean; bot?: string | null; linkedAccounts?: number };
		subtitles?: {
			configured: boolean;
			usedToday?: number;
			perDay?: number;
			auto?: { mode: string; perDay?: number; added24h?: number; status?: Record<string, number> };
		};
		cast: Telkkari[];
		osoitepalvelu: { configured: boolean; homeKnown: boolean };
		tvJakelu: { configured: boolean; versionName: string | null; versionCode: number | null };
	};

	let data = $state<Tila | null>(null);
	// Jellyfin-avaimet Sonarrin/Radarrin "Emby / Jellyfin" -yhteydelle (compose.arr.yaml). Avain näytetään vain kerran.
	type Avain = { app: string; created: string | null };
	let avaimet = $state<Avain[]>([]);
	let uusiApp = $state('Sonarr');
	let uusiAvain = $state<{ app: string; key: string } | null>(null);
	let avainVirhe = $state(false);
	let avainKesken = $state(false);

	async function lataaAvaimet(): Promise<void> {
		try {
			avaimet = (await get<{ keys: Avain[] }>('/api/admin/jellyfin-avaimet')).keys;
		} catch {
			avaimet = [];
		}
	}

	async function luoAvain(): Promise<void> {
		avainKesken = true;
		avainVirhe = false;
		try {
			uusiAvain = await post<{ app: string; key: string }>('/api/admin/jellyfin-avaimet', { app: uusiApp });
			await lataaAvaimet();
		} catch {
			avainVirhe = true;
		}
		avainKesken = false;
	}

	async function poistaAvain(app: string): Promise<void> {
		try {
			await del(`/api/admin/jellyfin-avaimet/${encodeURIComponent(app)}`);
			if (uusiAvain?.app === app) uusiAvain = null;
			await lataaAvaimet();
		} catch {
			avainVirhe = true;
		}
	}
	let failed = $state(false);
	let checking = $state(false);
	let checked = $state(false);

	async function load(tarkista = false): Promise<void> {
		try {
			data = await get<Tila>(`/api/admin/liitannaiset${tarkista ? '?tarkista=true' : ''}`);
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
		lataaAvaimet();
	});

	async function checkTvs(): Promise<void> {
		checking = true;
		await load(true);
		checked = true;
		checking = false;
	}

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleTimeString(dateLocale, { hour: '2-digit', minute: '2-digit' }) : '–';
	}

	function access(a: Telkkari['access']): string {
		if (a.all) return t.liitannaiset.castAll;
		const parts: string[] = [];
		if (a.admins) parts.push(t.liitannaiset.castAdmins);
		if (a.groups.length) parts.push(t.liitannaiset.castGroups(a.groups.join(', ')));
		return parts.join(', ') || '–';
	}
</script>

<section aria-labelledby="liitannaiset" data-liitannaiset>
	<h2 id="liitannaiset">{t.liitannaiset.title}</h2>
	<p class="muted small">{t.liitannaiset.intro}</p>
	{#if failed}
		<p class="notice error">{t.app.offline}</p>
	{:else if !data}
		<p class="muted">{t.app.loading}</p>
	{:else}
		<h3>{t.liitannaiset.services}</h3>
		<ul class="rows">
			{#each data.modules as m (m.id)}
				<li data-moduuli={m.id}>
					<span class="dot" class:ok={m.available} aria-hidden="true"></span>
					<p>
						<strong>{m.label}</strong>
						<span class="muted small">· {m.visibility === 'kaikki' ? t.liitannaiset.forAll : t.liitannaiset.forOwner}{m.homeOnly ? ` · ${t.liitannaiset.homeOnly}` : ''}</span><br />
						<span class="small">{m.keyRejected ? t.liitannaiset.keyRejected : m.available ? t.liitannaiset.ok : t.liitannaiset.down}</span>
						<span class="muted small">{m.hasKey && !m.keyRejected ? `· ${t.liitannaiset.keyGiven}` : ''}{m.checkedAt ? ` · ${t.liitannaiset.checked(when(m.checkedAt))}` : ''}</span>
					</p>
				</li>
			{/each}
			<li data-seerr>
				<span class="dot" class:ok={data.seerr.reachable} class:off={!data.seerr.configured} aria-hidden="true"></span>
				<p>
					<strong>{t.liitannaiset.seerr}</strong><br />
					<span class="small">
						{#if !data.seerr.configured}{t.liitannaiset.notConfigured}{:else if data.seerr.reachable}{t.liitannaiset.ok}{data.seerr.version ? ` · ${t.liitannaiset.version(data.seerr.version)}` : ''}{:else}{t.liitannaiset.down}{/if}
					</span>
				</p>
			</li>
			<li data-romm>
				<span class="dot" class:ok={data.romm?.reachable} class:off={!data.romm?.configured} aria-hidden="true"></span>
				<p>
					<strong>{t.liitannaiset.romm}</strong><br />
					<span class="small">
						{#if !data.romm?.configured}{t.liitannaiset.notConfigured}{:else if data.romm.reachable}{t.liitannaiset.ok} · {t.liitannaiset.rommGames(data.romm.games ?? 0)}{:else}{t.liitannaiset.down}{data.romm.error ? ` · ${data.romm.error}` : ''}{/if}
					</span>
				</p>
			</li>
			<li data-matrix>
				<span class="dot" class:ok={data.matrix.reachable} class:off={!data.matrix.configured} aria-hidden="true"></span>
				<p>
					<strong>{t.liitannaiset.matrix}</strong><br />
					<span class="small">
						{#if !data.matrix.configured}{t.liitannaiset.notConfigured}{:else if data.matrix.reachable}{t.liitannaiset.ok} · {t.liitannaiset.bot(data.matrix.bot ?? '–')} · {t.liitannaiset.linked(data.matrix.linkedAccounts ?? 0)}{:else}{t.liitannaiset.down}{/if}
					</span>
				</p>
			</li>
			<li data-subtitles>
				<span class="dot" class:ok={data.subtitles?.configured} class:off={!data.subtitles?.configured} aria-hidden="true"></span>
				<p>
					<strong>{t.liitannaiset.subtitles}</strong><br />
					<span class="small">
						{#if !data.subtitles?.configured}{t.liitannaiset.notConfigured}{:else}{t.liitannaiset.ok} · {t.liitannaiset.subtitlesUse(data.subtitles.usedToday ?? 0, data.subtitles.perDay ?? 0)}{#if data.subtitles.auto && data.subtitles.auto.mode !== 'off'}<br />{t.liitannaiset.subtitlesAuto(data.subtitles.auto.mode, data.subtitles.auto.status?.osuma ?? 0, data.subtitles.auto.status?.lisatty ?? 0, data.subtitles.auto.status?.ei_loytynyt ?? 0, data.subtitles.auto.added24h ?? 0)}{/if}{/if}
					</span>
				</p>
			</li>
			<li data-osoitepalvelu>
				<span class="dot" class:ok={data.osoitepalvelu.homeKnown} class:off={!data.osoitepalvelu.configured} aria-hidden="true"></span>
				<p>
					<strong>{t.liitannaiset.osoite}</strong><br />
					<span class="small">
						{#if !data.osoitepalvelu.configured}{t.liitannaiset.notConfigured}{:else}{data.osoitepalvelu.homeKnown ? t.liitannaiset.osoiteHome : t.liitannaiset.osoiteNoHome}{/if}
					</span>
				</p>
			</li>
			<li data-tv-jakelu>
				<span class="dot" class:ok={!!data.tvJakelu.versionName} class:off={!data.tvJakelu.configured} aria-hidden="true"></span>
				<p>
					<strong>{t.liitannaiset.tvJakelu}</strong><br />
					<span class="small">
						{#if !data.tvJakelu.configured}{t.liitannaiset.notConfigured}{:else if data.tvJakelu.versionName}{t.liitannaiset.tvPackage(data.tvJakelu.versionName, data.tvJakelu.versionCode ?? 0)}{:else}{t.liitannaiset.tvNone}{/if}
					</span>
					<br /><span class="muted small">{t.liitannaiset.tvMore}</span>
				</p>
			</li>
		</ul>

		<h3>{t.liitannaiset.jfKeys}</h3>
		<p class="muted small">{t.liitannaiset.jfKeysIntro}</p>
		{#if avaimet.length}
			<ul class="rows" data-jellyfin-avaimet>
				{#each avaimet as k (k.app)}
					<li data-avain={k.app}>
						<span class="dot ok" aria-hidden="true"></span>
						<p>
							<strong>{k.app}</strong>
							<span class="muted small">{k.created ? `· ${new Date(k.created).toLocaleDateString(dateLocale)}` : ''}</span>
						</p>
						<button class="btn" type="button" onclick={() => poistaAvain(k.app)}>{t.liitannaiset.jfKeyDelete}</button>
					</li>
				{/each}
			</ul>
		{/if}
		<form class="avain" onsubmit={(e) => { e.preventDefault(); luoAvain(); }}>
			<label>
				<span class="small">{t.liitannaiset.jfKeyApp}</span>
				<input class="input" bind:value={uusiApp} maxlength="40" pattern="[A-Za-z0-9 \-]+" required />
			</label>
			<button class="btn" type="submit" disabled={avainKesken} data-luo-avain>{t.liitannaiset.jfKeyCreate}</button>
		</form>
		{#if avainVirhe}<p class="notice error">{t.liitannaiset.jfKeyError}</p>{/if}
		{#if uusiAvain}
			<p class="notice" data-uusi-avain>
				{t.liitannaiset.jfKeyCreated(uusiAvain.app)}<br />
				<code>{uusiAvain.key}</code>
			</p>
		{/if}

		{#if data.cast.length}
			<h3>{t.liitannaiset.cast}</h3>
			<ul class="rows">
				{#each data.cast as c (c.id)}
					<li data-telkkari={c.id}>
						<span class="dot" class:ok={c.status.reachable} class:off={!checked && !c.status.reachable && !c.status.error} aria-hidden="true"></span>
						<p>
							<strong>{c.name}</strong> <span class="muted small">· {c.address} · {access(c.access)}</span><br />
							<span class="small">
								{#if c.status.error}{c.status.error}{:else if c.status.reachable}{t.liitannaiset.ok}{c.status.app?.name ? ` · ${t.liitannaiset.castApp(c.status.app.name)}` : ''}{:else}{t.liitannaiset.castUnknown}{/if}
							</span>
						</p>
					</li>
				{/each}
			</ul>
			<button class="btn" type="button" onclick={checkTvs} disabled={checking} data-tarkista-telkkarit>
				{checking ? t.liitannaiset.castChecking : t.liitannaiset.castCheck}
			</button>
		{/if}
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

	.avain {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		align-items: end;
	}

	.avain label {
		display: grid;
		gap: 0.2rem;
	}

	code {
		user-select: all;
		word-break: break-all;
	}

	h3 {
		font-size: var(--fs-m, 1.05rem);
		margin: 0.4rem 0 0;
	}

	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.8rem;
	}

	.rows li {
		display: flex;
		gap: 0.8rem;
		align-items: flex-start;
	}

	.rows p {
		margin: 0;
	}

	.dot {
		flex: none;
		width: 0.7rem;
		height: 0.7rem;
		margin-top: 0.4rem;
		border-radius: 50%;
		background: var(--lingon);
	}

	.dot.ok {
		background: #5bbf7a;
	}

	.dot.off {
		background: var(--line);
	}

	.small {
		font-size: var(--fs-s);
	}

	.btn {
		justify-self: start;
	}
</style>
