<script lang="ts">
	// Asennusvelho (Deplex J3) — "käyttöönotto" kuten uuden puhelimen asetus: yksi asia per ruutu, iso
	// otsikko, yksi pääpainike alhaalla, pisteet edistymiselle, liu'utus ruutujen välillä. Mobiili ensin.
	// Rajapinta: /api/setup/* (askeleet 0–1 asennustunnisteella, loput pääkäyttäjän istunnolla).
	import { onMount } from 'svelte';
	import { fly, fade, scale } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { goto } from '$app/navigation';
	import { ts } from '$lib/i18n/setup';
	import { KIELET, locale, type Kieli } from '$lib/i18n';
	import { api, ApiError } from '$lib/api';
	import { login, session } from '$lib/session.svelte';
	import Vaalea from '$lib/components/Vaalea.svelte';
	import PalveluYhteys, { type Tila as YhteysTila } from '$lib/components/PalveluYhteys.svelte';

	type Status = {
		needsSetup: boolean;
		version: string;
		appName: string;
		lang: string;
		publicUrl: string | null;
		publicUrlLocked?: boolean;
		httpWarning: boolean;
		oidcConfigured: boolean;
		hwaccel: string;
		jellyfin: { ready: boolean; version: string | null; error: string | null };
		db: string;
	};
	type Folder = { name: string; path: string; guess: 'movies' | 'tvshows' | 'music'; files: number; subfolders: number };
	type Lib = { path: string; name: string; type: 'movies' | 'tvshows' | 'music'; use: boolean };

	// Ruudut järjestyksessä. Pisteissä näkyvät vain "oikeat" askeleet (hello ja done eivät ole pisteitä).
	const SCREENS = ['hello', 'token', 'language', 'name', 'account', 'engine', 'libraries', 'services', 'address', 'done'] as const;
	type Screen = (typeof SCREENS)[number];
	const DOTS: Screen[] = ['token', 'language', 'name', 'account', 'engine', 'libraries', 'services', 'address'];

	let screen = $state<Screen>('hello');
	let dir = $state(1); // 1 = eteenpäin, -1 = taaksepäin (liu'utuksen suunta)
	let status = $state<Status | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let done = $state(false);

	let token = $state('');
	let name = $state('');
	let username = $state('');
	let email = $state('');
	let password = $state('');
	let password2 = $state('');
	let adminCreated = $state(false);
	let mounted = $state(true);
	let libs = $state<Lib[]>([]);
	let checks = $state<Record<string, unknown> | null>(null);
	// Deplex 0.3: valinnaiset palvelut ja osoite.
	let jarjestelma = $state<Record<string, YhteysTila & { url?: string | null; locked?: boolean }> | null>(null);
	let osoite = $state('');
	let osoiteTallennettu = $state(false);

	async function loadJarjestelma() {
		try {
			jarjestelma = await api('GET', '/api/admin/jarjestelma');
			osoite = jarjestelma?.osoite?.url ?? status?.publicUrl ?? location.origin;
		} catch (err) {
			fail(err);
		}
	}

	// IP-osoite tai localhost = kotiverkko; muuten verkkotunnus (näytetään ohje).
	const onVerkkotunnus = $derived.by(() => {
		try {
			const h = new URL(osoite).hostname;
			return !(h === 'localhost' || /^\d{1,3}(\.\d{1,3}){3}$/.test(h) || h.includes(':') || h.endsWith('.local') || h.endsWith('.lan'));
		} catch {
			return false;
		}
	});
	const httpVerkkotunnus = $derived(onVerkkotunnus && osoite.startsWith('http://'));

	async function saveAddress() {
		busy = true;
		error = null;
		try {
			await api('PUT', '/api/admin/jarjestelma/osoite', { arvo: { url: osoite }, pakota: true });
			osoiteTallennettu = true;
			go('done');
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	const headers: Record<string, string> = $derived(adminCreated ? ({} as Record<string, string>) : { 'X-Setup-Token': token.trim() });
	const dotIndex = $derived(DOTS.indexOf(screen));

	function fail(err: unknown) {
		if (err instanceof ApiError) {
			const known = ts.setup.errors as Record<string, unknown>;
			error = typeof known[err.code] === 'string' ? (known[err.code] as string) : `${ts.setup.errors.generic} (${err.code})`;
			if (err.data && typeof err.data.message === 'string') error += ` — ${err.data.message}`;
		} else {
			error = ts.login.errors.network;
		}
	}

	async function loadStatus() {
		try {
			status = await api<Status>('GET', '/api/setup/status');
			if (status && !status.needsSetup && !done && !adminCreated) goto('/', { replaceState: true });
		} catch (err) {
			fail(err);
		}
	}

	onMount(() => {
		loadStatus();
		const timer = setInterval(() => {
			if (screen === 'engine' && status && !status.jellyfin.ready) loadStatus();
		}, 4000);
		return () => clearInterval(timer);
	});

	function go(next: Screen) {
		dir = SCREENS.indexOf(next) >= SCREENS.indexOf(screen) ? 1 : -1;
		error = null;
		screen = next;
		if (next === 'libraries' && libs.length === 0) loadFolders();
		if ((next === 'services' || next === 'address') && !jarjestelma) loadJarjestelma();
		if (next === 'done' && !checks) finish();
	}

	function back() {
		const i = SCREENS.indexOf(screen);
		// Pääkäyttäjän luonnin jälkeen ei palata tunniste- ja tiliruutuihin.
		const prev = SCREENS[i - 1];
		if (!prev || (adminCreated && SCREENS.indexOf(prev) <= SCREENS.indexOf('account'))) return;
		go(prev);
	}

	function setLang(k: Kieli) {
		if (k === locale) return;
		const url = new URL(location.href);
		url.searchParams.set('kieli', k);
		sessionStorage.setItem('deplex-setup-token', token);
		location.href = url.toString();
	}

	onMount(() => {
		const t = sessionStorage.getItem('deplex-setup-token');
		if (t) {
			token = t;
			sessionStorage.removeItem('deplex-setup-token');
			screen = 'language';
		}
	});

	async function checkToken() {
		busy = true;
		error = null;
		try {
			await api('POST', '/api/setup/start', { token: token.trim() });
			go('language');
		} catch (err) {
			if (err instanceof ApiError && err.code === 'invalid_token') error = ts.setup.welcome.invalid;
			else fail(err);
		} finally {
			busy = false;
		}
	}

	async function createAdmin(e: SubmitEvent) {
		e.preventDefault();
		if (password !== password2) {
			error = ts.setup.admin.mismatch;
			return;
		}
		busy = true;
		error = null;
		try {
			await api('POST', '/api/setup/admin', { name, username, email: email || undefined, password }, { headers });
			adminCreated = true;
			await session.refresh();
			go('engine');
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function loadFolders() {
		busy = true;
		try {
			const r = await api<{ mounted: boolean; folders: Folder[] }>('GET', '/api/setup/folders', undefined, { headers });
			mounted = r.mounted;
			libs = r.folders.map((f) => ({ path: f.path, name: f.name.charAt(0).toUpperCase() + f.name.slice(1), type: f.guess, use: true }));
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function saveLibraries() {
		busy = true;
		error = null;
		try {
			const body = libs.filter((l) => l.use).map((l) => ({ name: l.name, type: l.type, paths: [l.path] }));
			await api('POST', '/api/setup/libraries', body, { headers });
			go('services');
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function finish() {
		busy = true;
		error = null;
		try {
			const r = await api<{ checks: Record<string, unknown> }>('POST', '/api/setup/finish', undefined, { headers });
			checks = r.checks;
			done = true;
			await session.loadMethods();
			await session.refresh();
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	const slide = (node: Element, p: { d: number }) => fly(node, { x: 48 * p.d, duration: 320, easing: cubicOut });
</script>

<Vaalea>
<main class="ob">
	<header class="top">
		{#if screen !== 'hello' && screen !== 'done' && !(adminCreated && screen === 'engine')}
			<button class="back" type="button" onclick={back}>
				<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M15 5l-7 7 7 7" /></svg><span>{ts.setup.back}</span>
			</button>
		{/if}
		{#if dotIndex >= 0}
			<ol class="dots" aria-label={ts.setup.stepOf(dotIndex + 1, DOTS.length)}>
				{#each DOTS as d, i}<li class:on={i === dotIndex} class:past={i < dotIndex}></li>{/each}
			</ol>
		{/if}
	</header>

	<div class="stage">
		{#key screen}
			<section class="screen" in:slide={{ d: dir }} out:fade={{ duration: 120 }}>
				{#if screen === 'hello'}
					<div class="hero">
						<h1 class="hello" in:scale={{ start: 0.92, duration: 700, easing: cubicOut }}>{ts.ob.hello}</h1>
						<p class="brand">{status?.appName ?? 'Deplex'}</p>
						<p class="lead">{ts.ob.helloLead}</p>
					</div>
					<div class="actions">
						<button class="cta" type="button" onclick={() => go('token')}>{ts.ob.start}</button>
					</div>
				{:else if screen === 'token'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M15 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0z"/><path d="M11 11v10m0-3h3m-3-3h4"/></svg></div>
					<h1 >{ts.setup.welcome.token}</h1>
					<p class="lead">{ts.setup.welcome.tokenHint}</p>
					<form class="form" onsubmit={(e) => { e.preventDefault(); checkToken(); }}>
						<input class="big" type="text" autocomplete="off" autocapitalize="none" spellcheck="false" placeholder="••••••••••••" bind:value={token} />
						{#if error}<p class="err" role="alert">{error}</p>{/if}
						{#if status?.httpWarning}<p class="hint">{ts.setup.welcome.httpWarning}</p>{/if}
						<div class="actions">
							<button class="cta" type="submit" disabled={busy || token.trim().length < 8}>{ts.setup.next}</button>
						</div>
					</form>
				{:else if screen === 'language'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg></div>
					<h1 >{ts.setup.welcome.language}</h1>
					<ul class="choice">
						{#each KIELET.filter((k) => !k.pilotti) as k}
							<li>
								<button type="button" class:sel={k.koodi === locale} onclick={() => setLang(k.koodi)}>
									<span>{k.nimi}</span>
									{#if k.koodi === locale}<svg class="tickmark" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L19 7" /></svg>{:else}<svg class="chev" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5l7 7-7 7" /></svg>{/if}
								</button>
							</li>
						{/each}
					</ul>
					<div class="actions">
						<button class="cta" type="button" onclick={() => go('name')}>{ts.setup.next}</button>
					</div>
				{:else if screen === 'name'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/></svg></div>
					<h1 >{ts.ob.nameTitle}</h1>
					<p class="lead">{ts.ob.nameLead}</p>
					<form class="form" onsubmit={(e) => { e.preventDefault(); if (name.trim()) go('account'); }}>
						<input class="big" type="text" required maxlength="40" autocomplete="name" placeholder={ts.setup.admin.name} bind:value={name} />
						{#if status?.oidcConfigured}
							<p class="hint">{ts.setup.admin.oidcNote}</p>
							<button class="link" type="button" onclick={() => login('/', false, 'oidc')}>{ts.setup.admin.oidcButton}</button>
						{/if}
						<div class="actions">
							<button class="cta" type="submit" disabled={!name.trim()}>{ts.setup.next}</button>
						</div>
					</form>
				{:else if screen === 'account'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="10" width="16" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg></div>
					<h1 >{ts.ob.accountTitle}</h1>
					<p class="lead">{ts.ob.accountLead}</p>
					<form class="form" onsubmit={createAdmin}>
						<label class="f"><span>{ts.setup.admin.username}</span><input class="big" type="text" required minlength="3" maxlength="32" pattern="[A-Za-z0-9._\-]+" autocomplete="username" autocapitalize="none" spellcheck="false" bind:value={username} /></label>
						<label class="f"><span>{ts.setup.admin.password}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password} /></label>
						<label class="f"><span>{ts.setup.admin.password2}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password2} /></label>
						<label class="f"><span>{ts.setup.admin.email}</span><input class="big" type="email" autocomplete="email" bind:value={email} /></label>
						{#if error}<p class="err" role="alert">{error}</p>{/if}
						<p class="hint">{ts.setup.admin.totpNote}</p>
						<div class="actions">
							<button class="cta" type="submit" disabled={busy}>{ts.ob.createAccount}</button>
						</div>
					</form>
				{:else if screen === 'engine'}
					<div class="hero">
						{#if status?.jellyfin.ready}
							<div class="check" in:scale={{ start: 0.5, duration: 500, easing: cubicOut }}><svg width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L19 7" /></svg></div>
							<h1 >{ts.ob.engineReady}</h1>
							<p class="lead">{ts.setup.engine.ready(status.jellyfin.version ?? '')} {ts.setup.engine.intro}</p>
						{:else if status?.jellyfin.error}
							<h1 >{ts.ob.engineWait}</h1>
							<p class="lead">{ts.setup.engine.error(status.jellyfin.error)}</p>
						{:else}
							<div class="spin" aria-busy="true"></div>
							<h1 >{ts.ob.engineWait}</h1>
							<p class="lead">{ts.setup.engine.starting}</p>
						{/if}
					</div>
					<div class="actions">
						<button class="cta" type="button" onclick={() => go('libraries')}>{ts.setup.next}</button>
					</div>
				{:else if screen === 'libraries'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg></div>
					<h1 >{ts.ob.libsTitle}</h1>
					<p class="lead">{ts.ob.libsLead}</p>
					{#if !mounted}
						<p class="err">{ts.setup.libraries.notMounted}</p>
					{:else if libs.length === 0 && !busy}
						<p class="hint">{ts.setup.libraries.none}</p>
					{/if}
					<ul class="choice libs">
						{#each libs as l (l.path)}
							<li class:off={!l.use}>
								<button type="button" class:sel={l.use} onclick={() => (l.use = !l.use)} aria-pressed={l.use}>
									<span class="lname"><input type="text" maxlength="60" bind:value={l.name} onclick={(e) => e.stopPropagation()} /><small>{l.path}</small></span>
									<select class="type" bind:value={l.type} onclick={(e) => e.stopPropagation()} aria-label={ts.setup.libraries.type}>
										<option value="movies">{ts.setup.libraries.types.movies}</option>
										<option value="tvshows">{ts.setup.libraries.types.tvshows}</option>
										<option value="music">{ts.setup.libraries.types.music}</option>
									</select>
									<span class="tick">{#if l.use}<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L19 7" /></svg>{/if}</span>
								</button>
							</li>
						{/each}
					</ul>
					{#if error}<p class="err" role="alert">{error}</p>{/if}
					<p class="hint">{ts.setup.libraries.firstScan}</p>
					<div class="actions">
						<button class="cta" type="button" disabled={busy || libs.length === 0} onclick={saveLibraries}>{ts.setup.next}</button>
						<button class="link" type="button" onclick={() => go('services')}>{ts.setup.skip}</button>
					</div>
				{:else if screen === 'services'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3v12m0 0l-4-4m4 4l4-4"/><path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/></svg></div>
					<h1>{ts.ob.svcTitle}</h1>
					<p class="lead">{ts.ob.svcLead}</p>
					{#if jarjestelma}
						<div class="yhteydet">
							<PalveluYhteys ryhma="sonarr" nimi="Sonarr" tila={jarjestelma.sonarr} />
							<PalveluYhteys ryhma="radarr" nimi="Radarr" tila={jarjestelma.radarr} />
							<PalveluYhteys ryhma="seerr" nimi="Seerr (Jellyseerr / Overseerr)" tila={jarjestelma.seerr} />
						</div>
					{:else}
						<div class="spin" aria-busy="true"></div>
					{/if}
					{#if error}<p class="err" role="alert">{error}</p>{/if}
					<div class="actions">
						<button class="cta" type="button" onclick={() => go('address')}>{ts.setup.next}</button>
						<button class="link" type="button" onclick={() => go('address')}>{ts.setup.skip}</button>
					</div>
				{:else if screen === 'address'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg></div>
					<h1>{ts.ob.addrTitle}</h1>
					<p class="lead">{ts.ob.addrLead}</p>
					{#if jarjestelma?.osoite?.locked}
						<p class="hint">{ts.ob.addrLocked}</p>
						<p class="big-url">{jarjestelma.osoite.url}</p>
						<div class="actions">
							<button class="cta" type="button" onclick={() => go('done')}>{ts.setup.finish}</button>
						</div>
					{:else}
						<form class="form" onsubmit={(e) => { e.preventDefault(); saveAddress(); }}>
							<label class="f"><span>{ts.ob.addrLabel}</span><input class="big" type="url" required bind:value={osoite} data-osoite /></label>
							{#if onVerkkotunnus}
								{#if httpVerkkotunnus}<p class="err">{ts.ob.addrHttpsWarn}</p>{/if}
								<h2 class="sub">{ts.ob.addrDomainTitle}</h2>
								<ul class="rows small" data-osoite-ohje>
									{#each ts.ob.addrDomain as row}<li><strong>{row.t}</strong><span>{row.d}</span></li>{/each}
								</ul>
								<p class="hint">{ts.ob.addrDocs}</p>
							{:else}
								<p class="hint">{ts.ob.addrIpNote}</p>
							{/if}
							{#if error}<p class="err" role="alert">{error}</p>{/if}
							<div class="actions">
								<button class="cta" type="submit" disabled={busy || !osoite}>{ts.setup.finish}</button>
								<button class="link" type="button" onclick={() => go('done')}>{ts.setup.skip}</button>
							</div>
						</form>
					{/if}
				{:else}
					<div class="hero">
						{#if checks}
							<div class="check" in:scale={{ start: 0.5, duration: 500, easing: cubicOut }}><svg width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L19 7" /></svg></div>
							<h1 >{ts.ob.doneTitle}</h1>
							<p class="lead">{ts.setup.summary.done}</p>
							<ul class="rows small">
								<li><strong>{ts.setup.summary.db}</strong><span>{checks.db === 'ok' ? ts.setup.summary.ok : ts.setup.summary.no}</span></li>
								<li><strong>{ts.setup.summary.jellyfin}</strong><span>{checks.jellyfin === 'ok' ? `${ts.setup.summary.ok} (${checks.jellyfinVersion ?? ''})` : ts.setup.summary.pending}</span></li>
								<li><strong>{ts.setup.steps[3]}</strong><span>{ts.setup.summary.libraries(Number(checks.libraries ?? 0))}</span></li>
								<li><strong>{ts.setup.summary.https}</strong><span>{checks.https ? ts.setup.summary.ok : ts.setup.summary.no}</span></li>
							</ul>
						{:else}
							<div class="spin" aria-busy="true"></div>
							{#if error}<p class="err" role="alert">{error}</p>{/if}
						{/if}
					</div>
					{#if checks}
						<div class="actions">
							<a class="cta" href="/">{ts.setup.summary.open}</a>
						</div>
					{/if}
				{/if}
			</section>
		{/key}
	</div>
	<footer class="foot">{status ? `Deplex ${status.version}` : ''}</footer>
</main>
</Vaalea>

<style>
	/* Yhteiset vaalean ilmeen säännöt: lib/styles/vaalea.css (Vaalea.svelte). Tässä vain käyttöönoton omat. */
	.ob {
		min-height: 100dvh;
		display: grid;
		grid-template-rows: auto 1fr auto;
		padding: max(0.75rem, env(safe-area-inset-top)) var(--gutter) max(0.75rem, env(safe-area-inset-bottom));
	}
	.yhteydet {
		display: grid;
		gap: 0.9rem;
		text-align: left;
	}
	.sub {
		font-size: 1.1rem;
		margin: 0.6rem 0 0;
	}
	.big-url {
		font-size: 1.2rem;
		font-weight: 600;
		word-break: break-all;
	}
	.top {
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		height: 3rem;
	}
	.back {
		grid-column: 1;
		justify-self: start;
		display: inline-flex;
		align-items: center;
		gap: 0.1rem;
		background: none;
		border: 0;
		color: var(--v-accent);
		font-weight: 500;
		font-size: 1rem;
		cursor: pointer;
		padding: 0.4rem 0.3rem;
	}
	.dots {
		grid-column: 2;
		display: flex;
		gap: 0.4rem;
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.dots li {
		width: 0.4rem;
		height: 0.4rem;
		border-radius: 999px;
		background: #d1d1d6;
		transition: all 0.3s ease;
	}
	.dots li.past {
		background: #aeaeb2;
	}
	.dots li.on {
		width: 1.2rem;
		background: var(--v-accent);
	}
	.stage {
		display: grid;
		place-items: start center;
		padding-top: clamp(1.5rem, 8vh, 5rem);
	}
	.screen {
		grid-area: 1 / 1;
		width: 100%;
		max-width: 24rem;
		display: grid;
		gap: 0.9rem;
		text-align: center;
		padding-bottom: 1rem;
	}
	.hello {
		font-size: clamp(3rem, 2rem + 5vw, 4.4rem);
		font-weight: 600;
		letter-spacing: -0.02em;
	}
	.brand {
		margin: 0;
		color: var(--v-hint);
		letter-spacing: 0.08em;
		text-transform: uppercase;
		font-size: 0.8rem;
	}
	.hero {
		display: grid;
		gap: 0.9rem;
		justify-items: center;
		padding-top: 1.5rem;
	}
	.form {
		display: grid;
		gap: 0.7rem;
		text-align: left;
	}
	.libs li.off {
		opacity: 0.5;
	}
	.lname {
		display: grid;
		gap: 0.1rem;
		flex: 1;
		min-width: 0;
	}
	.lname input {
		background: none;
		border: 0;
		padding: 0;
		font-weight: 600;
		color: var(--v-ink);
		min-width: 0;
	}
	.lname small {
		color: var(--v-hint);
		font-size: 0.76rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.type {
		flex: none;
		background: var(--v-press);
		border: 0;
		border-radius: 8px;
		padding: 0.35rem 0.5rem;
		font-size: 0.85rem;
		color: var(--v-ink);
	}
	.tick {
		width: 1.4rem;
		flex: none;
		display: grid;
		place-items: center;
		color: var(--v-accent);
	}
	.rows.small li {
		grid-template-columns: 1fr auto;
		align-items: center;
		gap: 1rem;
		padding: 0.55rem 0.9rem;
	}
	.actions {
		display: grid;
		gap: 0.3rem;
		justify-items: center;
		padding: 0.9rem 0 0.4rem;
		position: sticky;
		bottom: 0;
		background: linear-gradient(180deg, transparent, var(--v-bg) 35%);
	}
	.foot {
		text-align: center;
		color: var(--v-hint);
		font-size: 0.75rem;
		padding-top: 0.5rem;
	}
</style>
