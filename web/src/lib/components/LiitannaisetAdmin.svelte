<script lang="ts">
	import { onMount } from 'svelte';
	import { get } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// beta.33 (päätös 2.11.2026): Asetukset → Liitännäiset = Mediaan kytketyt palvelut (Kuvat, Pilvi, Pelit,
	// Toiveet/Seerr, Matrix, telkkarit, osoitepalvelu, TV-sovelluksen jakelu). Tila, ei muokkausta.

	type Moduuli = { id: string; label: string; url: string; visibility: 'kaikki' | 'paaprofiili'; available: boolean; homeOnly: boolean; checkedAt: string | null };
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
						<span class="small">{m.available ? t.liitannaiset.ok : t.liitannaiset.down}</span>
						<span class="muted small">{m.checkedAt ? `· ${t.liitannaiset.checked(when(m.checkedAt))}` : ''}</span>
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
