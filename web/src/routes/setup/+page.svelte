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
		lanUrl?: string | null;
		access?: 'home' | 'vpn' | 'domain' | null;
		httpWarning: boolean;
		oidcConfigured: boolean;
		hwaccel: string;
		jellyfin: { ready: boolean; version: string | null; error: string | null };
		db: string;
	};
	type LibType = 'movies' | 'tvshows' | 'music' | 'homevideos';
	type Folder = { name: string; path: string; guess: LibType; files: number; subfolders: number };
	type Lib = { path: string; name: string; type: LibType; use: boolean };

	// Ruudut järjestyksessä. Pisteissä näkyvät vain "oikeat" askeleet (hello ja done eivät ole pisteitä).
	const SCREENS = ['hello', 'token', 'language', 'name', 'account', 'engine', 'libraries', 'services', 'livetv', 'address', 'done'] as const;
	type Screen = (typeof SCREENS)[number];
	const DOTS: Screen[] = ['token', 'language', 'name', 'account', 'engine', 'libraries', 'services', 'livetv', 'address'];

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
	type EsimRivi = { name: string; kind: 'm3u'; url: string; count: number; guide: string };
	let jarjestelma = $state<Record<string, YhteysTila & { url?: string | null; locked?: boolean; esimerkkiTiedot?: { rivi: EsimRivi } }> | null>(null);
	let osoite = $state('');
	let osoiteTallennettu = $state(false);
	// Käyttötaso (koti, VPN, oma verkkotunnus): asentajan DEPLEX_ACCESS esivalitsee, muuten osoitteesta päätelty.
	const TASOT = ['home', 'vpn', 'domain'] as const;
	type Taso = (typeof TASOT)[number];
	let tasoValittu = $state<Taso | null>(null);
	// 0.6.0: suora TV ilman viritinlaitetta. Esimerkkikanava valmiiksi valittuna (päätös 3.12.2026).
	let tvEsimerkki = $state(true);
	let tvOma = $state('');
	let tvOmaOpas = $state('');
	let tvUudelleen = $state(false);
	let tvKaynnistyy = $state(false);

	async function saveLivetv() {
		if (jarjestelma?.viritin?.locked || (!tvEsimerkki && !tvOma.trim())) {
			go('address');
			return;
		}
		busy = true;
		error = null;
		try {
			// 0.8.0: esimerkki on tavallinen rivi kanavalähteissä, kuten oma lista.
			const tuners: Record<string, unknown>[] = [];
			if (tvEsimerkki && jarjestelma?.viritin?.esimerkkiTiedot?.rivi) tuners.push({ ...jarjestelma.viritin.esimerkkiTiedot.rivi });
			if (tvOma.trim()) tuners.push({ name: 'M3U', kind: 'm3u', url: tvOma.trim(), count: 2, guide: tvOmaOpas.trim() });
			const r = await api<{ restartNeeded?: boolean }>('PUT', '/api/admin/jarjestelma/viritin', { arvo: { tuners, guide: '' }, pakota: true });
			tvUudelleen = !!r.restartNeeded;
			go('address');
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	// Kanavalähteet otetaan valikkoon käyttöön uudelleenkäynnistyksessä: ydin sammuu, Docker käynnistää sen,
	// ja odotetaan, että se vastaa taas (enintään 90 s).
	async function kaynnistaTv() {
		tvKaynnistyy = true;
		try {
			await api('POST', '/api/admin/jarjestelma/uudelleenkaynnistys');
			await new Promise((r) => setTimeout(r, 3000));
			const raja = Date.now() + 90_000;
			while (Date.now() < raja) {
				try {
					await api('GET', '/api/setup/status');
					break;
				} catch {
					await new Promise((r) => setTimeout(r, 2000));
				}
			}
			await session.refresh();
		} catch {
			// Uudelleenkäynnistyksen voi tehdä myöhemmin ylläpidosta; velho ei pysähdy tähän.
		} finally {
			tvKaynnistyy = false;
			tvUudelleen = false;
		}
	}

	async function loadJarjestelma() {
		try {
			jarjestelma = await api('GET', '/api/admin/jarjestelma');
			osoite = jarjestelma?.osoite?.url ?? status?.publicUrl ?? location.origin;
			// 0.10.1: localhost toimii vain tällä koneella. Asentajan kertoma lähiverkko-osoite on parempi oletus.
			if (vainTamaKone(osoite) && !jarjestelma?.osoite?.locked) {
				if (status?.lanUrl) osoite = status.lanUrl;
				else if (!vainTamaKone(location.origin)) osoite = location.origin;
			}
		} catch (err) {
			fail(err);
		}
	}

	/** Osoite, joka toimii vain tällä koneella (perheen muut laitteet eivät tavoita sitä). */
	function vainTamaKone(url: string): boolean {
		try {
			const h = new URL(url).hostname.replace(/^\[|\]$/g, '');
			return h === 'localhost' || h.endsWith('.localhost') || h.startsWith('127.') || h === '::1' || h === '0.0.0.0';
		} catch {
			return false;
		}
	}
	const vainKone = $derived(vainTamaKone(osoite));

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
	const taso = $derived<Taso>(tasoValittu ?? status?.access ?? (onVerkkotunnus ? 'domain' : 'home'));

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
		if ((next === 'services' || next === 'livetv' || next === 'address') && !jarjestelma) loadJarjestelma();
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
			// 0.10.1: lisälevyn kansio saa yksilöllisen nimen, jos sama nimi on jo käytössä (puhdas asennustesti 5.12.2026:
			// kaksi "Elokuvat"-kirjastoa → Jellyfin teki "Elokuvat2", jota Deplex ei tunnistanut omakseen).
			const used = new Set<string>();
			libs = r.folders.map((f) => {
				let name = f.name.charAt(0).toUpperCase() + f.name.slice(1);
				const disk = /^\/media(\d)\//.exec(f.path)?.[1];
				if (used.has(name.toLowerCase()) && disk) name = ts.setup.libraries.extraDisk(name, Number(disk));
				for (let i = 2; used.has(name.toLowerCase()); i++) name = `${name} ${i}`;
				used.add(name.toLowerCase());
				return { path: f.path, name, type: f.guess, use: true };
			});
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
			const body = libs.filter((l) => l.use).map((l) => ({ name: l.name.trim(), type: l.type, paths: [l.path] }));
			const seen = new Set<string>();
			const dup = body.find((l) => (seen.has(l.name.toLowerCase()) ? true : (seen.add(l.name.toLowerCase()), false)));
			if (dup) {
				error = ts.setup.libraries.duplicate(dup.name);
				return;
			}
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
			if (tvUudelleen) await kaynnistaTv();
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

	// 0.3.1 (ilme): ikkunan alapalkki = Takaisin · pisteet · pääpainike, kuten Applen käyttöönottoapurissa.
	// Lomakeruuduissa pääpainike lähettää ruudun lomakkeen (form-attribuutti), muissa se on tavallinen painike.
	// Tervehdys- ja valmisruudulla pääpainike on keskellä sisältöä, joten alapalkissa ei ole sitä.
	type Paa = { label: string; disabled?: boolean; form?: string; action?: () => void };
	const paa = $derived.by((): Paa | null => {
		switch (screen) {
			case 'token':
				return { label: ts.setup.next, form: 'f-token', disabled: busy || token.trim().length < 8 };
			case 'language':
				return { label: ts.setup.next, action: () => go('name') };
			case 'name':
				return { label: ts.setup.next, form: 'f-name', disabled: !name.trim() };
			case 'account':
				return { label: ts.ob.createAccount, form: 'f-account', disabled: busy };
			case 'engine':
				return { label: ts.setup.next, action: () => go('libraries') };
			case 'libraries':
				return { label: ts.setup.next, action: saveLibraries, disabled: busy || libs.length === 0 };
			case 'services':
				return { label: ts.setup.next, action: () => go('livetv') };
			case 'livetv':
				return { label: ts.setup.next, form: 'f-tv', disabled: busy || !jarjestelma };
			case 'address':
				return jarjestelma?.osoite?.locked
					? { label: ts.setup.finish, action: () => go('done') }
					: { label: ts.setup.finish, form: 'f-addr', disabled: busy || !osoite };
			default:
				return null;
		}
	});
	const voiTakaisin = $derived(screen !== 'hello' && screen !== 'done' && !(adminCreated && screen === 'engine'));
</script>

<Vaalea>
<div class="ob">
	<div class="ikkuna" class:keskitetty={screen === 'hello' || screen === 'done'}>
	<header class="ikkuna-yla">
		<span class="tunnus"><img src="/icon-192.png" alt="" width="22" height="22" />{ts.setup.title}</span>
	</header>

	<div class="stage">
		{#key screen}
			<section class="screen" in:slide={{ d: dir }} out:fade={{ duration: 120 }}>
				{#if screen === 'hello'}
					<div class="hero">
						<img class="laatta" src="/icon-512.png" alt="" width="96" height="96" in:scale={{ start: 0.86, duration: 700, easing: cubicOut }} />
						<p class="brand">{status?.appName ?? 'Deplex'}{status ? ` · ${status.version}` : ''}</p>
						<h1 class="hello">{ts.ob.hello}</h1>
						<p class="lead">{ts.ob.helloLead}</p>
					</div>
					<div class="actions">
						<button class="cta pilleri iso" type="button" onclick={() => go('token')}>{ts.ob.start}<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12h14M13 6l6 6-6 6" /></svg></button>
					</div>
				{:else if screen === 'token'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M15 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0z"/><path d="M11 11v10m0-3h3m-3-3h4"/></svg></div>
					<h1 >{ts.setup.welcome.token}</h1>
					<p class="lead">{ts.setup.welcome.tokenHint}</p>
					<form class="form" id="f-token" onsubmit={(e) => { e.preventDefault(); checkToken(); }}>
						<input class="big" type="text" autocomplete="off" autocapitalize="none" spellcheck="false" placeholder="••••••••••••" bind:value={token} />
						{#if error}<p class="err" role="alert">{error}</p>{/if}
						{#if status?.httpWarning}<p class="hint">{ts.setup.welcome.httpWarning}</p>{/if}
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
				{:else if screen === 'name'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/></svg></div>
					<h1 >{ts.ob.nameTitle}</h1>
					<p class="lead">{ts.ob.nameLead}</p>
					<form class="form" id="f-name" onsubmit={(e) => { e.preventDefault(); if (name.trim()) go('account'); }}>
						<input class="big" type="text" required maxlength="40" autocomplete="name" placeholder={ts.setup.admin.name} bind:value={name} />
						{#if status?.oidcConfigured}
							<p class="hint">{ts.setup.admin.oidcNote}</p>
							<button class="link" type="button" onclick={() => login('/', false, 'oidc')}>{ts.setup.admin.oidcButton}</button>
						{/if}
					</form>
				{:else if screen === 'account'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="10" width="16" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></svg></div>
					<h1 >{ts.ob.accountTitle}</h1>
					<p class="lead">{ts.ob.accountLead}</p>
					<form class="form" id="f-account" onsubmit={createAdmin}>
						<label class="f"><span>{ts.setup.admin.username}</span><input class="big" type="text" required minlength="3" maxlength="32" pattern="[A-Za-z0-9._\-]+" autocomplete="username" autocapitalize="none" spellcheck="false" bind:value={username} /></label>
						<label class="f"><span>{ts.setup.admin.password}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password} /></label>
						<label class="f"><span>{ts.setup.admin.password2}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password2} /></label>
						<label class="f"><span>{ts.setup.admin.email}</span><input class="big" type="email" autocomplete="email" bind:value={email} /></label>
						{#if error}<p class="err" role="alert">{error}</p>{/if}
						<p class="hint">{ts.setup.admin.totpNote}</p>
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
										<option value="homevideos">{ts.setup.libraries.types.homevideos}</option>
									</select>
									<span class="tick">{#if l.use}<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12l5 5L19 7" /></svg>{/if}</span>
								</button>
							</li>
						{/each}
					</ul>
					{#if error}<p class="err" role="alert">{error}</p>{/if}
					{#if libs.some((l) => l.use && l.type === 'homevideos')}<p class="hint">{ts.setup.libraries.homevideosHint}</p>{/if}
					<p class="hint">{ts.setup.libraries.firstScan}</p>
					<div class="muut">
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
							<PalveluYhteys ryhma="romm" nimi="RomM" tila={jarjestelma.romm} />
						</div>
					{:else}
						<div class="spin" aria-busy="true"></div>
					{/if}
					{#if error}<p class="err" role="alert">{error}</p>{/if}

				{:else if screen === 'livetv'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="6" width="18" height="12" rx="2"/><path d="M8 3l4 3 4-3M8 21h8"/></svg></div>
					<h1>{ts.ob.tvTitle}</h1>
					<p class="lead">{ts.ob.tvLead}</p>
					{#if !jarjestelma}
						<div class="spin" aria-busy="true"></div>
					{:else if jarjestelma.viritin?.locked}
						<p class="hint">{ts.ob.tvLocked}</p>
						<form id="f-tv" onsubmit={(e) => { e.preventDefault(); go('address'); }}></form>
					{:else}
						<form class="form" id="f-tv" onsubmit={(e) => { e.preventDefault(); saveLivetv(); }} data-tv>
							<label class="valinta">
								<input type="checkbox" bind:checked={tvEsimerkki} data-tv-esimerkki />
								<span><strong>{ts.ob.tvExample('EbS')}</strong><small>{ts.ob.tvExampleNote}</small></span>
							</label>
							{#if tvEsimerkki && jarjestelma.viritin?.esimerkkiTiedot?.rivi}
								{@const r = jarjestelma.viritin.esimerkkiTiedot.rivi}
								<div class="rivi" data-tv-rivi>
									<p>{ts.ob.tvExampleRow}</p>
									<dl>
										<dt>{ts.ob.tvRowName}</dt><dd>{r.name}</dd>
										<dt>{ts.ob.tvRowList}</dt><dd><code>{r.url}</code></dd>
										<dt>{ts.ob.tvRowGuide}</dt><dd><code>{r.guide}</code></dd>
									</dl>
								</div>
							{/if}
							<label class="f"><span>{ts.ob.tvOwn}</span><input type="url" bind:value={tvOma} placeholder="https://…/channels.m3u" data-tv-oma /></label>
							{#if tvOma.trim()}
								<label class="f"><span>{ts.ob.tvOwnGuide}</span><input type="url" bind:value={tvOmaOpas} placeholder="https://…/guide.xml" data-tv-oma-opas /></label>
							{/if}
							<p class="hint">{ts.ob.tvOwnHint}</p>
							{#if error}<p class="err" role="alert">{error}</p>{/if}
							<div class="muut">
								<button class="link" type="button" onclick={() => go('address')} data-tv-ohita>{ts.setup.skip}</button>
							</div>
						</form>
					{/if}

				{:else if screen === 'address'}
					<div class="icon" aria-hidden="true"><svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/></svg></div>
					<h1>{ts.ob.addrTitle}</h1>
					<p class="lead">{ts.ob.addrLead}</p>
					<p class="varoitus" role="note" data-varoitus>{ts.ob.accessWarn(location.port || '8080')}</p>
					<h2 class="sub">{ts.ob.accessTitle}</h2>
					<div class="tasot" role="radiogroup" aria-label={ts.ob.accessTitle}>
						{#each TASOT as t (t)}
							<button type="button" role="radio" aria-checked={taso === t} class="taso" class:valittu={taso === t} data-taso={t} onclick={() => (tasoValittu = t)}>
								<strong>{ts.ob.access[t].t}</strong>
								<span class="kaavio" aria-hidden="true">
									{#each ts.ob.access[t].kaavio as k, i (i)}{#if i}<span class="nuoli">→</span>{/if}<span class="laatikko" class:loppu={i === ts.ob.access[t].kaavio.length - 1}>{k}</span>{/each}
								</span>
								<small>{ts.ob.access[t].d}</small>
							</button>
						{/each}
					</div>
					{#if status?.access && taso !== status.access}<p class="hint" data-taso-asentaja>{ts.ob.accessFromInstaller}</p>{/if}
					{#if jarjestelma?.osoite?.locked}
						<p class="hint">{ts.ob.addrLocked}</p>
						<p class="big-url">{jarjestelma.osoite.url}</p>
					{:else}
						<form class="form" id="f-addr" onsubmit={(e) => { e.preventDefault(); saveAddress(); }}>
							<label class="f"><span>{ts.ob.addrLabel}</span><input class="big" type="url" required bind:value={osoite} data-osoite /></label>
							{#if vainKone}<p class="varoitus" data-osoite-localhost>{ts.ob.addrLocalhostWarn(status?.lanUrl ?? null)}</p>{/if}
							{#if taso === 'domain' || onVerkkotunnus}
								{#if httpVerkkotunnus}<p class="err">{ts.ob.addrHttpsWarn}</p>{/if}
								<h2 class="sub">{ts.ob.addrDomainTitle}</h2>
								<ul class="rows small" data-osoite-ohje>
									{#each ts.ob.addrDomain as row (row.t)}<li><strong>{row.t}</strong><span>{row.d}</span></li>{/each}
								</ul>
							{:else if taso === 'vpn'}
								<ul class="rows small" data-vpn-ohje>
									{#each ts.ob.addrVpn as row (row.t)}<li><strong>{row.t}</strong><span>{row.d}</span></li>{/each}
								</ul>
							{:else}
								<p class="hint">{ts.ob.addrIpNote}</p>
							{/if}
							<p class="hint"><a href={`${ts.ob.accessGuideUrl}#${taso === 'home' ? 'level-1-at-home' : taso === 'vpn' ? 'level-2-vpn' : 'level-3-your-own-domain'}`} target="_blank" rel="noopener" data-taso-ohje>{ts.ob.accessGuide} ↗</a></p>
							{#if error}<p class="err" role="alert">{error}</p>{/if}
							<div class="muut">
								<button class="link" type="button" onclick={() => go('done')}>{ts.setup.skip}</button>
							</div>
						</form>
					{/if}
				{:else}
					<div class="hero">
						{#if checks}
							<svg class="piirtyva" width="80" height="80" viewBox="0 0 52 52" aria-hidden="true"><circle cx="26" cy="26" r="24" fill="none" /><path d="M15 27l7 7 15-15" fill="none" /></svg>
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
							{#if tvKaynnistyy}<p class="hint" data-tv-kaynnistyy>{ts.ob.tvRestarting}</p>{/if}
							{#if error}<p class="err" role="alert">{error}</p>{/if}
						{/if}
					</div>
					{#if checks}
						<div class="actions">
							<a class="cta pilleri iso" href="/">{ts.setup.summary.open}<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12h14M13 6l6 6-6 6" /></svg></a>
						</div>
					{/if}
				{/if}
			</section>
		{/key}
	</div>

	{#if paa || voiTakaisin}
		<footer class="ikkuna-ala">
			<div class="ala-vasen">
				{#if voiTakaisin}
					<button class="pilleri toissij" type="button" onclick={back}>
						<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 18l-6-6 6-6" /></svg><span>{ts.setup.back}</span>
					</button>
				{/if}
			</div>
			{#if dotIndex >= 0}
				<ol class="dots" aria-label={ts.setup.stepOf(dotIndex + 1, DOTS.length)}>
					{#each DOTS as d, i (d)}<li class:on={i === dotIndex} class:past={i < dotIndex}></li>{/each}
				</ol>
			{/if}
			<div class="ala-oikea">
				{#if paa}
					<!-- Oma painike joka ruudulle: muuten seuraavan ruudun lomake lähtisi samalla painalluksella. -->
					{#key screen}
						<button
							class="cta pilleri"
							type={paa.form ? 'submit' : 'button'}
							form={paa.form}
							disabled={paa.disabled}
							onclick={(e) => {
								if (paa && !paa.form) {
									e.preventDefault();
									paa.action?.();
								}
							}}
							data-paa
						>
							<span>{paa.label}</span><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 18l6-6-6-6" /></svg>
						</button>
					{/key}
				{/if}
			</div>
		</footer>
	{/if}
	</div>
	<footer class="foot">{status ? `Deplex ${status.version}` : ''}</footer>
</div>
</Vaalea>

<style>
	.rivi {
		padding: 0.6rem 0.8rem;
		border-radius: 12px;
		border: 1px dashed color-mix(in srgb, currentColor 25%, transparent);
		font-size: 0.85rem;
	}
	.rivi p {
		margin: 0 0 0.4rem;
	}
	.rivi dl {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 0.2rem 0.7rem;
		margin: 0;
	}
	.rivi dt {
		opacity: 0.7;
	}
	.rivi dd {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.varoitus {
		margin: 0.2rem 0 0.4rem;
		padding: 0.7rem 0.9rem;
		border-radius: 12px;
		border: 1px solid color-mix(in srgb, #c2410c 45%, transparent);
		background: color-mix(in srgb, #f97316 12%, transparent);
		line-height: 1.45;
		font-size: 0.92rem;
	}
	.varoitus::before {
		content: '⚠ ';
		font-weight: 700;
	}
	.tasot {
		display: grid;
		gap: 0.5rem;
		margin-bottom: 0.6rem;
	}
	.taso {
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
		text-align: start;
		padding: 0.75rem 0.9rem;
		border: 1px solid color-mix(in srgb, currentColor 18%, transparent);
		border-radius: 14px;
		background: transparent;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.taso.valittu {
		border-color: var(--v-accent, #2563eb);
		box-shadow: 0 0 0 2px color-mix(in srgb, var(--v-accent, #2563eb) 35%, transparent);
	}
	.taso small {
		opacity: 0.75;
		line-height: 1.4;
	}
	.kaavio {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.3rem;
		font-size: 0.8rem;
	}
	.laatikko {
		padding: 0.15rem 0.5rem;
		border-radius: 8px;
		border: 1px solid color-mix(in srgb, currentColor 25%, transparent);
		white-space: nowrap;
	}
	.laatikko.loppu {
		font-weight: 600;
	}
	.nuoli {
		opacity: 0.6;
	}
	.valinta {
		display: flex;
		gap: 0.75rem;
		align-items: flex-start;
		text-align: start;
		padding: 0.8rem 0.9rem;
		border: 1px solid color-mix(in srgb, currentColor 18%, transparent);
		border-radius: 14px;
		cursor: pointer;
	}
	.valinta input {
		margin-top: 0.2rem;
		width: 1.2rem;
		height: 1.2rem;
		flex: none;
	}
	.valinta span {
		display: flex;
		flex-direction: column;
		gap: 0.3rem;
	}
	.valinta small {
		opacity: 0.75;
		line-height: 1.4;
	}
	/* Yhteiset vaalean ilmeen säännöt: lib/styles/vaalea.css (Vaalea.svelte). Tässä vain käyttöönoton omat. */
	.ob {
		min-height: calc(100dvh - 3.25rem);
		display: grid;
		grid-template-rows: 1fr auto;
		justify-items: center;
		align-items: center;
		gap: 0.6rem;
		padding: 0.4rem clamp(0.6rem, 3vw, 2rem) max(0.6rem, env(safe-area-inset-bottom));
	}
	/* Lasinen käyttöönottoikkuna (0.3.1, idea: Applen käyttöönottoapuri). */
	.ikkuna {
		width: min(100%, 40rem);
		min-height: min(40rem, calc(100dvh - 7.5rem));
		display: grid;
		grid-template-rows: auto 1fr auto;
		border-radius: clamp(22px, 3vw, 30px);
		background: var(--v-glass);
		backdrop-filter: blur(36px) saturate(180%);
		-webkit-backdrop-filter: blur(36px) saturate(180%);
		border: 1px solid var(--v-stroke);
		box-shadow:
			0 24px 60px -12px var(--v-shadow),
			0 4px 16px -2px rgb(0 0 0 / 0.04),
			inset 0 1px 0 var(--v-highlight);
		position: relative;
		z-index: 1;
	}
	.ikkuna-yla {
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 1.1rem 1.25rem 0;
	}
	.tunnus {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
		font-size: 0.8rem;
		font-weight: 500;
		color: var(--v-sub);
		letter-spacing: -0.005em;
	}
	.tunnus img {
		border-radius: 6px;
	}
	.ikkuna-ala {
		position: sticky;
		bottom: 0;
		display: grid;
		grid-template-columns: 1fr auto 1fr;
		align-items: center;
		gap: 0.75rem;
		padding: 0.9rem clamp(0.9rem, 3vw, 1.6rem) max(0.9rem, env(safe-area-inset-bottom));
		border-top: 1px solid var(--v-stroke);
		background: var(--v-glass-ala);
		backdrop-filter: blur(24px) saturate(180%);
		-webkit-backdrop-filter: blur(24px) saturate(180%);
		border-bottom-left-radius: inherit;
		border-bottom-right-radius: inherit;
	}
	.ala-vasen {
		justify-self: start;
	}
	.ala-oikea {
		justify-self: end;
	}
	.muut {
		display: grid;
		justify-items: center;
	}
	.laatta {
		width: 6rem;
		height: 6rem;
		border-radius: 1.6rem;
		box-shadow: 0 16px 34px -10px rgb(20 40 80 / 0.45);
		margin-bottom: 0.6rem;
	}
	.piirtyva circle {
		stroke: var(--v-ok);
		stroke-width: 2.8;
		stroke-dasharray: 166;
		stroke-dashoffset: 166;
		animation: piirra 0.65s cubic-bezier(0.22, 1, 0.36, 1) forwards;
	}
	.piirtyva path {
		stroke: var(--v-ok);
		stroke-width: 3.2;
		stroke-linecap: round;
		stroke-linejoin: round;
		stroke-dasharray: 48;
		stroke-dashoffset: 48;
		animation: piirra 0.42s cubic-bezier(0.22, 1, 0.36, 1) 0.45s forwards;
	}
	@keyframes piirra {
		to {
			stroke-dashoffset: 0;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.piirtyva circle,
		.piirtyva path {
			animation: none;
			stroke-dashoffset: 0;
		}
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
	.dots {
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
		background: var(--v-dot);
		transition: all 0.3s ease;
	}
	.dots li.past {
		background: var(--v-dot-past);
	}
	.dots li.on {
		width: 1.2rem;
		background: var(--v-accent);
	}
	.stage {
		display: grid;
		place-items: start center;
		padding: clamp(1rem, 5vh, 2.6rem) clamp(1.1rem, 5vw, 3rem) 1rem;
	}
	.keskitetty .stage {
		place-items: center;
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
		padding: 1rem 0 0.4rem;
	}
	.foot {
		text-align: center;
		color: var(--v-hint);
		font-size: 0.75rem;
		padding-top: 0.5rem;
	}
</style>
