<script lang="ts">
	// Deplex 0.3 (päätös 9.11.2026): palvelimen asetukset ylläpidosta — osoite, Sonarr/Radarr/Seerr, tekstitykset,
	// suoran TV:n virittimet, laitteistokiihdytys, kirjautumistavat ja ominaisuuksien kytkimet. Rajapinta
	// /api/admin/jarjestelma; salaisuuksia ei koskaan palauteta (kentät jäävät tyhjiksi).
	import { onMount } from 'svelte';
	import { api, ApiError } from '$lib/api';
	import { ts } from '$lib/i18n/setup';
	import { dateLocale } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import PalveluYhteys from './PalveluYhteys.svelte';

	// 0.19.0: Tila on jaettu osiin; `kohta` näyttää vain yhden ryhmän (ilman: kaikki, kuten ennen).
	let { kohta = null }: { kohta?: string | null } = $props();
	const nayta = (k: string) => !kohta || kohta === k;

	type Ryhmat = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
	type Viritin = { name: string; kind: 'hdhomerun' | 'm3u'; url: string; count: number; guide?: string };

	let data = $state<Ryhmat | null>(null);
	let viestit = $state<Record<string, { ok: boolean; text: string }>>({});
	let busy = $state<string | null>(null);
	let restarting = $state(false);

	// Lomakkeiden tila
	let osoite = $state('');
	let os = $state({ username: '', password: '', apiKey: '' });
	let virittimet = $state<Viritin[]>([]);
	let opas = $state('');
	let hw = $state('none');
	let oidc = $state({ label: '', issuer: '', clientId: '', clientSecret: '', scopes: '', groupsClaim: '', allowedGroups: '', adminGroup: '' });
	let kyt = $state({ cast: true, lataus: true, tvLinkki: true, tvUrl: '', mobiiliLinkki: false, mobiiliUrl: '' });

	async function load() {
		data = await api<Ryhmat>('GET', '/api/admin/jarjestelma');
		osoite = data.osoite.url ?? location.origin;
		os = { username: data.opensubtitles.username ?? '', password: '', apiKey: '' };
		const saved = Array.isArray(data.viritin.saved) ? data.viritin.saved : data.viritin.tuners;
		virittimet = (saved ?? []).map((t: Viritin) => ({ ...t, guide: t.guide ?? '' }));
		opas = data.viritin.guide ?? '';
		hw = data.kiihdytys.current ?? 'none';
		const o = data.oidc;
		oidc = { label: o.label, issuer: o.issuer, clientId: o.clientId, clientSecret: '', scopes: o.scopes, groupsClaim: o.groupsClaim, allowedGroups: o.allowedGroups, adminGroup: o.adminGroup };
		kyt = { ...data.ominaisuudet };
	}

	// 0.8.0: valmiin reunan suojauskortti (vain luku).
	type Reuna = {
		kaytossa: boolean;
		verkkotunnus?: string;
		varmenne?: { ok: boolean; luotettu?: boolean; myontaja?: string; voimassaAsti?: string; paivia?: number; virhe?: string };
		crowdsec?: { ok: boolean; estetyt?: number; virhe?: string };
	};
	let reuna = $state<Reuna | null>(null);
	async function lataaReuna() {
		try {
			reuna = await api<Reuna>('GET', '/api/admin/reuna');
		} catch {
			reuna = null;
		}
	}
	const pvm = (iso?: string) => (iso ? new Date(iso).toLocaleDateString(dateLocale, { day: 'numeric', month: 'numeric', year: 'numeric' }) : '');

	onMount(() => {
		load();
		lataaReuna();
	});

	function selitys(err: unknown): string {
		if (err instanceof ApiError) return (typeof err.data?.message === 'string' ? err.data.message : null) ?? err.code;
		return 'network';
	}

	async function tallenna(ryhma: string, arvo: unknown, salaisuudet: Record<string, string> = {}, pakota = false) {
		busy = ryhma;
		try {
			const clean = Object.fromEntries(Object.entries(salaisuudet).filter(([, v]) => v.trim()));
			const r = await api<{ restartNeeded?: boolean; note?: string }>('PUT', `/api/admin/jarjestelma/${ryhma}`, { arvo, salaisuudet: clean, pakota });
			viestit[ryhma] = { ok: true, text: r.note ?? ts.adm.saved };
			await load();
			if (ryhma === 'ominaisuudet') await session.loadConfig();
		} catch (err) {
			viestit[ryhma] = { ok: false, text: selitys(err) };
		} finally {
			busy = null;
		}
	}

	async function poista(ryhma: string) {
		busy = ryhma;
		try {
			await api('DELETE', `/api/admin/jarjestelma/${ryhma}`);
			viestit[ryhma] = { ok: true, text: ts.adm.saved };
			await load();
		} catch (err) {
			viestit[ryhma] = { ok: false, text: selitys(err) };
		} finally {
			busy = null;
		}
	}

	async function restart() {
		restarting = true;
		try {
			await api('POST', '/api/admin/jarjestelma/uudelleenkaynnistys');
		} catch {
			/* yhteys katkeaa */
		}
		// Odotetaan, että ydin vastaa taas.
		for (let i = 0; i < 60; i++) {
			await new Promise((r) => setTimeout(r, 2000));
			try {
				const res = await fetch('/healthz');
				if (res.ok) {
					location.reload();
					return;
				}
			} catch {
				/* vielä alhaalla */
			}
		}
		restarting = false;
	}
</script>

{#snippet tila(ryhma: string)}
	{#if viestit[ryhma]}<p class="msg" class:err={!viestit[ryhma].ok} role="status" data-viesti={ryhma}>{viestit[ryhma].text}</p>{/if}
{/snippet}

<section aria-labelledby="jarjestelma" data-jarjestelma data-kohta={kohta}>
	<h2 id="jarjestelma" class:piilossa={!!kohta}>{ts.adm.title}</h2>
	<p class="muted small">{ts.adm.intro}</p>
	{#if !data}
		<p class="muted">…</p>
	{:else}
		{#if data.restartNeeded}
			<div class="notice" data-uudelleenkaynnistys>
				<p>{ts.adm.restartNeeded}</p>
				<button class="btn" type="button" disabled={restarting} onclick={restart}>{restarting ? ts.adm.restarting : ts.adm.restart}</button>
			</div>
		{/if}

		{#if reuna?.kaytossa && nayta('osoite')}
			<!-- 0.8.0: valmis reuna -->
			<article data-reuna>
				<h3>{ts.adm.edgeTitle}</h3>
				<p class="muted small">{ts.adm.edgeIntro(reuna.verkkotunnus ?? '')}</p>
				<ul class="reuna small">
					<li class:ok={reuna.varmenne?.ok} class:varo={!reuna.varmenne?.ok} data-reuna-varmenne>
						<strong>{ts.adm.edgeCert}</strong>
						{#if reuna.varmenne?.virhe}
							{ts.adm.edgeCertError(reuna.varmenne.virhe)}
						{:else if reuna.varmenne}
							{ts.adm.edgeCertInfo(reuna.varmenne.myontaja ?? '', pvm(reuna.varmenne.voimassaAsti), reuna.varmenne.paivia ?? 0)}
							{#if !reuna.varmenne.luotettu}<br />{ts.adm.edgeCertUntrusted}{/if}
						{/if}
					</li>
					<li class:ok={reuna.crowdsec?.ok} class:varo={!reuna.crowdsec?.ok} data-reuna-crowdsec>
						<strong>CrowdSec</strong>
						{reuna.crowdsec?.ok ? ts.adm.edgeBans(reuna.crowdsec.estetyt ?? 0) : (reuna.crowdsec?.virhe ?? '')}
					</li>
				</ul>
				<div class="row">
					<button class="btn quiet" type="button" onclick={lataaReuna} data-reuna-paivita>{ts.adm.edgeRefresh}</button>
					<a class="small" href={`${ts.ob.accessGuideUrl}#level-3-your-own-domain`} target="_blank" rel="noopener">{ts.ob.accessGuide} ↗</a>
				</div>
			</article>
		{/if}

		<!-- Osoite -->
		{#if nayta('osoite')}
		<article data-ryhma="osoite">
			<h3>{ts.adm.address}</h3>
			{#if data.osoite.locked}
				<p class="small">{data.osoite.url} · <span class="muted">{ts.adm.locked}</span></p>
			{:else}
				<form class="row" onsubmit={(e) => { e.preventDefault(); tallenna('osoite', { url: osoite }, {}, true); }}>
					<input type="url" required bind:value={osoite} aria-label={ts.adm.address} />
					<button class="btn" type="submit" disabled={busy === 'osoite'}>{ts.adm.save}</button>
				</form>
				<p class="muted small">{ts.ob.accessWarn(location.port || '8080')} <a href={ts.ob.accessGuideUrl} target="_blank" rel="noopener">{ts.ob.accessGuide} ↗</a></p>
			{/if}
			{@render tila('osoite')}
		</article>
		{/if}

		<!-- Palvelut -->
		{#if nayta('palvelut')}
		<article data-ryhma="palvelut">
			<h3>{ts.adm.services}</h3>
			<div class="grid">
				<PalveluYhteys ryhma="sonarr" nimi="Sonarr" tila={data.sonarr} onsaved={load} />
				<PalveluYhteys ryhma="radarr" nimi="Radarr" tila={data.radarr} onsaved={load} />
				<PalveluYhteys ryhma="seerr" nimi="Seerr" tila={data.seerr} onsaved={() => { load(); session.loadConfig(); }} />
				<PalveluYhteys ryhma="romm" nimi="RomM" tila={data.romm} onsaved={() => { load(); session.loadConfig(); }} />
				<PalveluYhteys ryhma="immich" nimi="Immich" tila={data.immich} onsaved={() => { load(); session.loadConfig(); session.refresh(); }} />
			</div>
		</article>
		{/if}

		<!-- Tekstitykset -->
		{#if nayta('tekstitykset')}
		<article data-ryhma="opensubtitles">
			<h3>{ts.adm.subs}</h3>
			{#if data.opensubtitles.locked}
				<p class="small muted">{ts.adm.locked}</p>
			{:else}
				<p class="muted small">{ts.adm.subsHint}</p>
				<form class="stack" onsubmit={(e) => { e.preventDefault(); tallenna('opensubtitles', { username: os.username }, { password: os.password, apiKey: os.apiKey }); }}>
					<label>{ts.adm.username}<input required bind:value={os.username} autocomplete="off" /></label>
					<label>{ts.adm.password}<input type="password" required={!data.opensubtitles.hasPassword} bind:value={os.password} autocomplete="off" placeholder={data.opensubtitles.hasPassword ? ts.adm.secretSaved : ''} /></label>
					<label>{ts.adm.apiKey}<input type="password" required={!data.opensubtitles.hasKey} bind:value={os.apiKey} autocomplete="off" placeholder={data.opensubtitles.hasKey ? ts.adm.secretSaved : ''} /></label>
					<div class="row">
						<button class="btn" type="submit" disabled={busy === 'opensubtitles'}>{ts.adm.save}</button>
						{#if data.opensubtitles.active}<button class="btn quiet" type="button" onclick={() => poista('opensubtitles')}>{ts.adm.remove}</button>{/if}
					</div>
				</form>
			{/if}
			{@render tila('opensubtitles')}
		</article>
		{/if}

		<!-- DVR -->
		{#if nayta('suoratv')}
		<article data-ryhma="viritin">
			<h3>{ts.adm.dvr}</h3>
			{#if data.viritin.locked}
				<ul class="small">{#each data.viritin.tuners as t}<li>{t.name} · {t.kind} · {t.url} · {t.count}{#if t.guide} · {t.guide}{/if}</li>{/each}</ul>
				<p class="small muted">{ts.adm.locked}</p>
			{:else}
				<p class="muted small">{ts.adm.dvrHint}</p>
				<form class="stack" onsubmit={(e) => { e.preventDefault(); tallenna('viritin', { tuners: virittimet, guide: opas }); }}>
					{#each virittimet as v, i (i)}
						{@const ex = v.url === data.viritin.esimerkkiTiedot.rivi.url}
						<div class="lahde" data-lahde={ex ? 'esimerkki' : 'oma'}>
							<div class="tuner">
								<input aria-label={ts.adm.tunerName} placeholder={ts.adm.tunerName} required maxlength="60" bind:value={v.name} />
								<select aria-label={ts.adm.tunerKind} bind:value={v.kind}><option value="m3u">{ts.adm.kindM3u}</option><option value="hdhomerun">{ts.adm.kindHdhr}</option></select>
								<input aria-label={ts.adm.tunerUrl} placeholder={v.kind === 'm3u' ? 'https://…/channels.m3u' : 'http://192.168.1.50'} required bind:value={v.url} />
								<input aria-label={ts.adm.tunerCount} type="number" min="1" max="16" bind:value={v.count} />
								<button class="btn quiet" type="button" aria-label={ts.adm.remove} onclick={() => virittimet.splice(i, 1)} data-poista-lahde>✕</button>
							</div>
							{#if v.kind === 'm3u'}
								<label class="small">{ts.adm.tunerGuide}<input bind:value={v.guide} placeholder="https://…/guide.xml" data-lahde-opas /></label>
							{/if}
							{#if ex}
								<div class="esimerkki" data-esimerkki-selitys>
									<p><strong>{ts.adm.exampleOn(data.viritin.esimerkkiTiedot.nimi, data.viritin.esimerkkiTiedot.numero)}</strong></p>
									<p class="small">{ts.adm.exampleParts}</p>
									<ul class="small">
										<li>{ts.adm.exampleM3u} <a href={data.viritin.esimerkkiTiedot.m3uPolku} target="_blank" rel="noopener">{ts.adm.exampleOpen}</a></li>
										<li>{ts.adm.exampleGuide} <a href={data.viritin.esimerkkiTiedot.opasPolku} target="_blank" rel="noopener">{ts.adm.exampleOpen}</a></li>
									</ul>
									<p class="small muted">{ts.adm.exampleNote} <a href={data.viritin.esimerkkiTiedot.lahde} target="_blank" rel="noopener noreferrer">{ts.adm.exampleSource}</a> · <a href={data.viritin.esimerkkiTiedot.ehdot} target="_blank" rel="noopener noreferrer">{data.viritin.esimerkkiTiedot.lisenssi}</a></p>
								</div>
							{/if}
						</div>
					{/each}
					<div class="row">
						<button class="btn quiet" type="button" onclick={() => virittimet.push({ name: '', kind: 'm3u', url: '', count: 2, guide: '' })} data-lisaa-viritin>{ts.adm.addTuner}</button>
						{#if !virittimet.some((v) => v.url === data!.viritin.esimerkkiTiedot.rivi.url)}
							<button class="btn quiet" type="button" onclick={() => virittimet.push({ ...data!.viritin.esimerkkiTiedot.rivi })} data-lisaa-esimerkki>{ts.adm.exampleAdd(data.viritin.esimerkkiTiedot.nimi)}</button>
						{/if}
					</div>
					<label>{ts.adm.guide}<input bind:value={opas} placeholder="/livetv/guide.xml" /></label>
					<div class="row">
						<button class="btn" type="submit" disabled={busy === 'viritin'}>{ts.adm.save}</button>
					</div>
				</form>
			{/if}
			{@render tila('viritin')}
		</article>
		{/if}

		<!-- GPU -->
		{#if nayta('gpu')}
		<article data-ryhma="kiihdytys">
			<h3>{ts.adm.gpu}</h3>
			{#if !data.kiihdytys.engineReady}
				<p class="muted small">{ts.adm.gpuNotReady}</p>
			{:else if data.kiihdytys.devices.length}
				<p class="small" data-gpu-laitteet>{ts.adm.gpuDevices(data.kiihdytys.devices.join(', '))}</p>
			{:else}
				<p class="muted small" data-gpu-ohje>{ts.adm.gpuNone}</p>
			{/if}
			{#if data.kiihdytys.locked}
				<p class="small">{ts.adm.gpuModes[data.kiihdytys.current] ?? data.kiihdytys.current} · <span class="muted">{ts.adm.locked}</span></p>
			{:else}
				<form class="row" onsubmit={(e) => { e.preventDefault(); tallenna('kiihdytys', { hwaccel: hw }); }}>
					<select bind:value={hw} aria-label={ts.adm.gpu}>
						{#each data.kiihdytys.options as o}<option value={o}>{ts.adm.gpuModes[o] ?? o}</option>{/each}
					</select>
					<button class="btn" type="submit" disabled={busy === 'kiihdytys'}>{ts.adm.save}</button>
				</form>
			{/if}
			{@render tila('kiihdytys')}
		</article>
		{/if}

		<!-- Kirjautuminen -->
		{#if nayta('kirjautuminen')}
		<article data-ryhma="oidc">
			<h3>{ts.adm.login}</h3>
			<p class="muted small">{ts.adm.loginHint}</p>
			{#if data.oidc.redirectUri}<p class="small"><code>{ts.adm.redirect(data.oidc.redirectUri)}</code></p>{/if}
			{#if data.oidc.locked}
				<p class="small">{data.oidc.issuer} · <span class="muted">{ts.adm.locked}</span></p>
			{:else}
				<form class="stack" onsubmit={(e) => { e.preventDefault(); const { clientSecret, ...arvo } = oidc; tallenna('oidc', arvo, { clientSecret }); }}>
					<label>{ts.adm.oidcLabel}<input bind:value={oidc.label} maxlength="40" /></label>
					<label>{ts.adm.issuer}<input type="url" required bind:value={oidc.issuer} placeholder="https://auth.example.org/application/o/deplex/" /></label>
					<label>{ts.adm.clientId}<input required bind:value={oidc.clientId} /></label>
					<label>{ts.adm.clientSecret}<input type="password" required={!data.oidc.hasSecret} bind:value={oidc.clientSecret} placeholder={data.oidc.hasSecret ? ts.adm.secretSaved : ''} autocomplete="off" /></label>
					<label>{ts.adm.scopes}<input bind:value={oidc.scopes} placeholder="openid profile email" /></label>
					<label>{ts.adm.groupsClaim}<input bind:value={oidc.groupsClaim} placeholder="groups" /></label>
					<label>{ts.adm.allowedGroups}<input bind:value={oidc.allowedGroups} placeholder="role-admin,role-user" /></label>
					<label>{ts.adm.adminGroup}<input bind:value={oidc.adminGroup} placeholder="role-admin" /></label>
					<div class="row">
						<button class="btn" type="submit" disabled={busy === 'oidc'}>{ts.adm.save}</button>
						{#if data.oidc.active}<button class="btn quiet" type="button" onclick={() => poista('oidc')}>{ts.adm.remove}</button>{/if}
					</div>
				</form>
			{/if}
			{@render tila('oidc')}
		</article>
		{/if}

		<!-- Kytkimet -->
		{#if nayta('ominaisuudet')}
		<article data-ryhma="ominaisuudet">
			<h3>{ts.adm.features}</h3>
			<form class="stack" onsubmit={(e) => { e.preventDefault(); tallenna('ominaisuudet', kyt); }}>
				<label class="check"><input type="checkbox" bind:checked={kyt.cast} data-kytkin="cast" />{ts.adm.cast}</label>
				<label class="check"><input type="checkbox" bind:checked={kyt.lataus} data-kytkin="lataus" />{ts.adm.download}</label>
				<label class="check"><input type="checkbox" bind:checked={kyt.tvLinkki} data-kytkin="tv" />{ts.adm.tvLink}</label>
				{#if kyt.tvLinkki}<label>{ts.adm.tvUrl}<input type="url" bind:value={kyt.tvUrl} /></label>{/if}
				<label class="check"><input type="checkbox" bind:checked={kyt.mobiiliLinkki} data-kytkin="mobiili" />{ts.adm.mobileLink}</label>
				{#if kyt.mobiiliLinkki}<label>{ts.adm.mobileUrl}<input type="url" bind:value={kyt.mobiiliUrl} placeholder="https://…" /></label>{/if}
				<div class="row"><button class="btn" type="submit" disabled={busy === 'ominaisuudet'}>{ts.adm.save}</button></div>
			</form>
			{@render tila('ominaisuudet')}
		</article>
		{/if}
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 1.2rem;
	}
	h2 {
		font-size: var(--fs-l);
	}
	h3 {
		font-size: var(--fs-m, 1.05rem);
		margin: 0;
	}
	.piilossa {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip: rect(0 0 0 0);
		white-space: nowrap;
	}
	/* 0.19.0: kapeneminen sallittu; ennen kanavalähteiden rivi levitti lomakkeen kortin yli (palaute 7.12.2026). */
	article,
	article > *,
	.stack,
	.stack > *,
	.lahde,
	.lahde > * {
		min-width: 0;
	}
	article {
		display: grid;
		gap: 0.6rem;
		padding: 1rem;
		border: 1px solid var(--line);
		border-radius: var(--radius, 12px);
	}
	.grid {
		display: grid;
		gap: 0.8rem;
		grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
	}
	.stack {
		display: grid;
		gap: 0.55rem;
		max-width: 36rem;
	}
	.stack label {
		display: grid;
		gap: 0.2rem;
		font-size: var(--fs-s);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		align-items: center;
	}
	/* 0.32.2: tämän sivun tekstikentät ja valinnat näyttävät samalta kuin muualla (.input); ne olivat selaimen oletusharmaita. */
	input:not([type='checkbox']),
	select {
		min-height: 2.6rem;
		padding: 0.45rem 0.75rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		background: var(--night-1);
		color: var(--snow);
	}
	input:not([type='checkbox']):focus-visible,
	select:focus-visible {
		outline: var(--focus);
		outline-offset: 1px;
	}
	.row input {
		flex: 1;
		min-width: 14rem;
	}
	.reuna {
		list-style: none;
		padding: 0;
		margin: 0.4rem 0;
		display: grid;
		gap: 0.4rem;
	}
	.reuna li {
		padding: 0.5rem 0.7rem;
		border-radius: 10px;
		border-left: 4px solid var(--border, rgba(127, 127, 127, 0.4));
		background: color-mix(in srgb, currentColor 4%, transparent);
	}
	.reuna li.ok {
		border-left-color: #16a34a;
	}
	.reuna li.varo {
		border-left-color: #c2410c;
	}
	.reuna strong {
		margin-right: 0.4rem;
	}
	.esimerkki {
		border: 1px solid var(--border, rgba(127, 127, 127, 0.3));
		border-radius: 10px;
		padding: 0.6rem 0.8rem;
	}
	.esimerkki p {
		margin: 0 0 0.4rem;
	}
	.tuner {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, auto) minmax(0, 2fr) 4.5rem auto;
		gap: 0.4rem;
	}
	.tuner > input,
	.tuner > select,
	.lahde label input {
		min-width: 0;
		width: 100%;
		box-sizing: border-box;
	}
	.esimerkki,
	.small {
		overflow-wrap: anywhere;
	}
	@media (max-width: 640px) {
		.tuner {
			grid-template-columns: 1fr 1fr;
		}
	}
	.check {
		display: flex !important;
		align-items: center;
		gap: 0.5rem;
	}
	.msg {
		margin: 0;
		font-size: var(--fs-s);
		color: var(--ok, #3fb37f);
	}
	.msg.err {
		color: var(--danger, #e5534b);
	}
	.notice {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
		align-items: center;
		padding: 0.8rem 1rem;
		border-radius: var(--radius, 12px);
		background: rgb(240 180 60 / 0.15);
	}
	.notice p {
		margin: 0;
	}
	code {
		user-select: all;
		word-break: break-all;
	}
</style>
