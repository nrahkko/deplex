<script lang="ts">
	import { goto } from '$app/navigation';
	import { androidille } from '$lib/android';
	import { page } from '$app/state';
	import { del, post } from '$lib/api';
	import { bugReport } from '$lib/bugreport.svelte';
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import { livetv } from '$lib/livetv.svelte';
	import { music } from '$lib/music.svelte';
	import { radiopaja } from '$lib/radiopaja.svelte';
	import { session } from '$lib/session.svelte';
	import { matka } from '$lib/matka.svelte';
	import type { Me } from '$lib/types';
	import Avatar from './Avatar.svelte';
	import Icon from './Icon.svelte';
	import YksityinenPin from './YksityinenPin.svelte';
	import { get } from '$lib/api';
	import { tk } from '$lib/i18n/kirjastot';
	import { ti } from '$lib/i18n/idea';
	import { vaihdaYksityinen, yksityinen } from '$lib/yksityinen.svelte';
	import { tv } from '$lib/i18n/valikko';
	import type { Library } from '$lib/types';
	import Logo from './Logo.svelte';

	let menuOpen = $state(false);
	// 0.9.0: yksityiset kirjastot (haetaan, kun valikko avataan).
	type YTila = { available: boolean; pinSet: boolean; unlocked: boolean; canSetPin: boolean };
	let ytila = $state<YTila | null>(null);
	let ypin = $state<YksityinenPin>();
	let yviesti = $state('');

	async function haeYksityinen() {
		if (!profile || profile.kind === 'child' || session.me?.kind === 'laite') return;
		try {
			ytila = await get<YTila>('/api/yksityinen');
		} catch {
			ytila = null;
		}
	}

	function avaaYksityinen() {
		yviesti = '';
		if (!ytila) return;
		if (ytila.unlocked) {
			menuOpen = false;
			vaihdaYksityinen(true);
		} else if (ytila.pinSet) {
			menuOpen = false;
			ypin?.open('avaa');
		} else if (ytila.canSetPin) {
			menuOpen = false;
			ypin?.open('aseta');
		} else yviesti = tk.noPin;
	}

	async function lukitseYksityinen() {
		try {
			await post('/api/yksityinen/lukitse');
		} finally {
			vaihdaYksityinen(false);
		}
	}
	let appsOpen = $state(false);
	let scrolled = $state(false);
	let menuEl = $state<HTMLDivElement>();
	let appsEl = $state<HTMLDivElement>();

	const APP_ICONS: Record<string, string> = { kuvat: 'kuvat', pilvi: 'pilvi', tekoaly: 'tekoaly', pelit: 'pelit', musiikki: 'musiikki', livetv: 'tv' };

	const profile = $derived(session.me?.profile);
	const path = $derived(page.url.pathname);

	// 0.20.0 (palaute 7.12.2026): yläpalkissa vain ryhmät Koti · Elokuvat · Videot · Sarjat · (Suora TV) · Musiikki · Kuvat.
	// Ryhmän kirjastot (levyt ja kansiot) avautuvat alavalikkoon hiirellä tai napautuksella. Yhden kohteen ryhmä on suora linkki.
	type Linkki = { href: string; nimi: string; active: boolean; data?: string; kirjasto?: string };
	type Ryhma = { id: string; nimi: string; linkit: Linkki[] };
	const osioNyt = $derived(page.url.searchParams.get('osio') ?? '');
	const kirjastoLinkki = (l: Library): Linkki => ({ href: `/kirjasto/${l.id}`, nimi: l.name, active: path === `/kirjasto/${l.id}`, kirjasto: l.name });
	const ryhmat = $derived.by<Ryhma[]>(() => {
		const libs = catalog.libraries.filter((l) => !l.radio);
		const tyyppi = (ts: string[]) => libs.filter((l) => ts.includes(l.type)).map(kirjastoLinkki);
		const muut = libs.filter((l) => !['movies', 'tvshows', 'music'].includes(l.type)).map(kirjastoLinkki);
		const radio = catalog.libraries.find((l) => l.radio);
		const musiikki = tyyppi(['music']);
		if (radio && profile?.kind !== 'child' && !yksityinen.paalla) {
			const rp = path === '/radiopaja';
			if (session.songWishes || (!session.radioLive && !session.radioPodcasts))
				musiikki.push({ href: '/radiopaja', nimi: radio.name, active: rp && (osioNyt === '' || osioNyt === 'kappaleet'), data: 'radiopaja' });
			if (session.radioLive) musiikki.push({ href: '/radiopaja?osio=live', nimi: t.radiopaja.tabs.live, active: rp && (osioNyt === 'live' || (!session.songWishes && osioNyt === '')), data: 'live' });
			if (session.radioPodcasts)
				musiikki.push({ href: '/radiopaja?osio=podcastit', nimi: t.radiopaja.tabs.podcastit, active: rp && (osioNyt === 'podcastit' || (!session.songWishes && !session.radioLive && osioNyt === '')), data: 'podcastit' });
		}
		const kuvat: Linkki[] = session.me?.kuvat?.nakyy && !yksityinen.paalla ? [{ href: '/kuvat', nimi: tv.kuvat, active: path === '/kuvat' }] : [];
		return [
			{ id: 'elokuvat', nimi: tv.elokuvat, linkit: tyyppi(['movies']) },
			{ id: 'videot', nimi: tv.videot, linkit: muut },
			{ id: 'sarjat', nimi: tv.sarjat, linkit: tyyppi(['tvshows']) },
			{ id: 'musiikki', nimi: tv.musiikki, linkit: musiikki },
			{ id: 'kuvat', nimi: tv.kuvat, linkit: kuvat }
		].filter((r) => r.linkit.length > 0);
	});

	let auki = $state<string | null>(null);
	let paikka = $state({ left: 0, top: 0 });
	let sulkuAjastin: ReturnType<typeof setTimeout> | undefined;
	let navEl = $state<HTMLElement>();

	function avaa(id: string, nappi: HTMLElement): void {
		clearTimeout(sulkuAjastin);
		const r = nappi.getBoundingClientRect();
		paikka = { left: Math.max(8, Math.min(r.left - 12, window.innerWidth - 272)), top: r.bottom + 6 };
		auki = id;
	}
	let hiiriAvasi = 0;
	function vaihda(e: MouseEvent, id: string): void {
		e.stopPropagation();
		// Hiiri avasi juuri osoittimen tullessa: sama klikkaus ei saa sulkea sitä heti.
		if (auki === id && performance.now() - hiiriAvasi < 700) return;
		if (auki === id) auki = null;
		else avaa(id, e.currentTarget as HTMLElement);
	}
	// Hiirellä alavalikko aukeaa osoittimen alle; kosketusnäytöllä vain napautuksesta (ei hover-tilaa).
	function hiiriYlla(e: PointerEvent, id: string): void {
		if (e.pointerType !== 'mouse') return;
		if (auki !== id) hiiriAvasi = performance.now();
		avaa(id, e.currentTarget as HTMLElement);
	}
	function hiiriPois(e: PointerEvent): void {
		if (e.pointerType !== 'mouse') return;
		clearTimeout(sulkuAjastin);
		sulkuAjastin = setTimeout(() => (auki = null), 220);
	}
	function pysy(): void {
		clearTimeout(sulkuAjastin);
	}
	function nappain(e: KeyboardEvent, id: string): void {
		if (e.key === 'Escape') auki = null;
		if ((e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') && auki !== id) {
			e.preventDefault();
			avaa(id, e.currentTarget as HTMLElement);
			setTimeout(() => (document.querySelector('.alavalikko a') as HTMLElement | null)?.focus(), 0);
		}
	}
	$effect(() => {
		// Sivun vaihtuessa alavalikko sulkeutuu.
		void page.url.href;
		auki = null;
	});

	function onScroll() {
		scrolled = window.scrollY > 24;
		auki = null;
	}

	function onDocClick(e: MouseEvent) {
		if (auki && !(e.target as HTMLElement).closest?.('.alavalikko, .ryhma')) auki = null;
		if (menuOpen && menuEl && !menuEl.contains(e.target as Node)) menuOpen = false;
		if (appsOpen && appsEl && !appsEl.contains(e.target as Node)) appsOpen = false;
	}

	async function switchProfile() {
		menuOpen = false;
		// 0.23.0: puhelinsovelluksessa profiili valitaan sovelluksessa (sama profiili soittimelle ja sivulle).
		if (!yksityinen.paalla && androidille({ t: 'profiilit' })) return;
		if (yksityinen.paalla) {
			// Profiilin vaihto lukitsee yksityisen tilan; sovellus ladataan tavallisena.
			await del('/api/session/profile').catch(() => {});
			vaihdaYksityinen(false);
			return;
		}
		music.stop();
		radiopaja.stop();
		const me = await del<Me>('/api/session/profile');
		catalog.reset();
		livetv.reset();
		session.set(me);
		// Uusi profiili aloittaa kotinäkymästä: sillä ei välttämättä ole pääsyä nykyiseen näkymään.
		await goto('/', { replaceState: true });
	}

	function reportBug() {
		menuOpen = false;
		bugReport.open('valikko');
	}

	function suggestIdea() {
		menuOpen = false;
		bugReport.openIdea();
	}

	async function logout() {
		menuOpen = false;
		if (androidille({ t: 'ulos' })) return;
		music.stop();
		radiopaja.stop();
		try {
			const r = await post<{ redirect: string }>('/auth/logout');
			location.href = r.redirect || '/';
		} catch {
			location.href = '/';
		}
	}
</script>

<svelte:window onscroll={onScroll} onclick={onDocClick} onresize={() => (auki = null)} onkeydown={(e) => e.key === 'Escape' && (auki = null)} />

<header class:scrolled data-osa="ylapalkki">
	<a class="skip" href="#sisalto" data-nav="ohita">{t.nav.skip}</a>
	<a class="mark" href="/" aria-label={session.appName}><Logo nimi={session.appName} /></a>
	<nav aria-label={t.nav.menu} bind:this={navEl} data-osa="navigaatio">
		<a href="/" class:active={path === '/'} data-nav="koti">{t.nav.home}</a>
		{#each ryhmat as r (r.id)}
			{#if r.id === 'musiikki' && livetv.enabled && !yksityinen.paalla}
				<a href="/tv" class:active={path === '/tv'} data-nav="tv">{t.livetv.nav}</a>
			{/if}
			{#if r.linkit.length === 1}
				<a href={r.linkit[0].href} class:active={r.linkit[0].active} title={r.linkit[0].kirjasto && r.linkit[0].kirjasto !== r.nimi ? r.linkit[0].kirjasto : undefined} data-kirjasto={r.linkit[0].kirjasto} data-nav={r.id} data-nav-radiopaja={r.linkit[0].data === 'radiopaja' ? '' : undefined} data-nav-kuvat={r.id === 'kuvat' ? '' : undefined}>{r.nimi}</a>
			{:else}
				<button
					type="button"
					class="ryhma"
					class:active={r.linkit.some((l) => l.active)}
					class:auki={auki === r.id}
					aria-haspopup="true"
					aria-expanded={auki === r.id}
					aria-controls={`alavalikko-${r.id}`}
					onclick={(e) => vaihda(e, r.id)}
					onpointerenter={(e) => hiiriYlla(e, r.id)}
					onpointerleave={hiiriPois}
					onkeydown={(e) => nappain(e, r.id)}
					data-nav={r.id}
				>{r.nimi}<Icon name="chevronDown" size="0.85em" /></button>
			{/if}
		{/each}
		{#if !ryhmat.some((r) => r.id === 'musiikki') && livetv.enabled && !yksityinen.paalla}
			<a href="/tv" class:active={path === '/tv'} data-nav="tv">{t.livetv.nav}</a>
		{/if}
	</nav>
	{#each ryhmat as r (r.id)}
		{#if auki === r.id && r.linkit.length > 1}
			<!-- Alavalikko kiinteästi yläpalkin alle (yläpalkin vieritettävä rivi ei leikkaa sitä). -->
			<div
				class="alavalikko"
				id={`alavalikko-${r.id}`}
				role="group"
				aria-label={r.nimi}
				style={`left:${paikka.left}px;top:${paikka.top}px`}
				onpointerenter={pysy}
				onpointerleave={hiiriPois}
				data-alavalikko={r.id}
			>
				{#each r.linkit as l (l.href)}
					<a href={l.href} class:active={l.active} aria-current={l.active ? 'page' : undefined} onclick={() => (auki = null)} data-alalinkki={l.data} data-kirjasto={l.kirjasto}>{l.nimi}</a>
				{/each}
			</div>
		{/if}
	{/each}
	<div class="tools">
		{#if yksityinen.paalla}
			<span class="yksityinen" data-yksityinen-tila><Icon name="lock" />{tk.banner}
				<button type="button" class="btn quiet" onclick={lukitseYksityinen} data-yksityinen-lukitse>{tk.lock}</button></span>
		{/if}
		<a class="icon-btn" href="/haku" aria-label={t.nav.search} class:active={path === '/haku'}><Icon name="search" size="1.35em" /></a>
		{#if catalog.modules.length && !yksityinen.paalla}
			<div class="apps" bind:this={appsEl}>
				<button
					type="button"
					class="icon-btn"
					class:active={appsOpen}
					aria-haspopup="menu"
					aria-expanded={appsOpen}
					aria-label={t.services.menu}
					onclick={(e) => {
						e.stopPropagation();
						menuOpen = false;
						appsOpen = !appsOpen;
					}}
				>
					<Icon name="grid" size="1.25em" />
				</button>
				{#if appsOpen}
					<div class="menu" role="menu">
						<p class="menu-name">{t.services.menu}</p>
						{#each catalog.modules as m (m.id)}
							{#if m.reachable === false}
								<span class="away" role="menuitem" aria-disabled="true" title={m.awayMessage || t.services.homeOnly}>
									<Icon name={m.icon ?? APP_ICONS[m.id] ?? 'grid'} />{m.label}<small>{t.services.homeOnlyShort}</small>
								</span>
							{:else}
								<a role="menuitem" href={m.url} rel="noopener" style={m.color ? `--kortti-vari: ${m.color}` : undefined}><Icon name={m.icon ?? APP_ICONS[m.id] ?? 'grid'} />{m.label}</a>
							{/if}
						{/each}
					</div>
				{/if}
			</div>
		{/if}
		{#if profile}
			<div class="profile" bind:this={menuEl}>
				<button
					type="button"
					class="who"
					aria-haspopup="menu"
					aria-expanded={menuOpen}
					aria-label={`${profile.name}, ${t.nav.menu}`}
					onclick={(e) => {
						e.stopPropagation();
						appsOpen = false;
						menuOpen = !menuOpen;
						if (menuOpen) haeYksityinen();
					}}
				>
					<Avatar name={profile.name} color={profile.avatarColor} image={profile.avatar} size="2.3rem" />
				</button>
				{#if menuOpen}
					<div class="menu" role="menu">
						<p class="menu-name">{profile.name}</p>
						<button role="menuitem" type="button" class="bug" onclick={reportBug} title={t.bug.button}><Icon name="bug" />{t.bug.button}</button>
						<button role="menuitem" type="button" class="idea" onclick={suggestIdea} data-valikko-idea><Icon name="idea" />{ti.menu}</button>
						{#if matka.sallittu || matka.lataukset.length > 0}
							<a role="menuitem" href="/lataukset" onclick={() => (menuOpen = false)} data-valikko-lataukset><Icon name="download" />{t.matka.otsikko}</a>
						{/if}
						<a role="menuitem" href="/asetukset" onclick={() => (menuOpen = false)}><Icon name="settings" />{t.nav.settings}</a>
						<!-- beta.59: ylläpito omana näkymänään (ylläpitäjän pääprofiili). -->
						{#if session.me?.account.isAdmin && session.me.kind !== 'laite' && session.me.profile?.kind === 'owner'}
							<a role="menuitem" href="/yllapito" onclick={() => (menuOpen = false)} data-valikko-yllapito><Icon name="palvelin" />{t.asetukset.yllapito}</a>
						{/if}
						{#if yksityinen.paalla}
							<button role="menuitem" type="button" onclick={() => vaihdaYksityinen(false)} data-valikko-yksityinen-pois><Icon name="lock" />{tk.menuLeave}</button>
						{:else if ytila?.available}
							<button role="menuitem" type="button" onclick={avaaYksityinen} data-valikko-yksityinen><Icon name="lock" />{tk.menuPrivate}</button>
							{#if yviesti}<p class="yviesti" role="status">{yviesti}</p>{/if}
						{/if}
						<button role="menuitem" type="button" onclick={switchProfile}><Icon name="user" />{t.nav.switchProfile}</button>
						<button role="menuitem" type="button" onclick={logout}><Icon name="logout" />{t.nav.logout}</button>
						<!-- 0.8.1: versio näkyviin; linkki julkaisun muutoksiin. -->
						{#if session.version}
							<a
								role="menuitem"
								class="versio"
								href={`https://github.com/nrahkko/deplex/releases/tag/v${session.version}`}
								target="_blank"
								rel="noopener"
								onclick={() => (menuOpen = false)}
								data-valikko-versio
							><span>Deplex {session.version}</span><small>{t.nav.whatsNew} ↗</small></a>
						{/if}
					</div>
				{/if}
			</div>
		{/if}
	</div>
</header>
<YksityinenPin bind:this={ypin} rajapinta="/api/yksityinen" paluu="/" unohtui={!!ytila?.canSetPin} ondone={() => vaihdaYksityinen(true)} />

<style>
	.yksityinen {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0.2rem 0.3rem 0.2rem 0.7rem;
		border-radius: 999px;
		background: color-mix(in oklab, var(--accent, #d9a441) 22%, transparent);
		font-size: var(--fs-s);
		white-space: nowrap;
	}
	.yviesti {
		margin: 0;
		padding: 0.3rem 0.9rem;
		font-size: var(--fs-s);
		max-width: 16rem;
	}
	header {
		position: sticky;
		top: 0;
		z-index: 20;
		display: flex;
		align-items: center;
		gap: clamp(1rem, 2.4vw, 2.6rem);
		height: 4.2rem;
		padding: 0 var(--gutter);
		margin-bottom: -4.2rem;
		background: linear-gradient(180deg, color-mix(in oklab, var(--night-0) 78%, transparent), transparent);
		transition: background 0.25s var(--ease), box-shadow 0.25s var(--ease);
	}

	header.scrolled {
		background: color-mix(in oklab, var(--night-0) 92%, transparent);
		box-shadow: 0 1px 0 var(--line);
		backdrop-filter: blur(10px);
	}

	.skip {
		position: absolute;
		left: -999px;
	}

	.skip:focus-visible {
		left: var(--gutter);
		top: 0.6rem;
		padding: 0.4rem 0.8rem;
		background: var(--sun);
		color: var(--sun-ink);
	}

	.mark {
		display: inline-flex;
		align-items: center;
		flex: none;
		border-radius: 6px;
		color: var(--snow);
	}

	nav {
		display: flex;
		gap: clamp(0.9rem, 1.8vw, 1.8rem);
		overflow-x: auto;
		scrollbar-width: none;
		min-width: 0;
		padding: 0.3rem;
	}

	nav::-webkit-scrollbar {
		display: none;
	}

	nav a,
	nav .ryhma {
		position: relative;
		white-space: nowrap;
		color: var(--frost);
		font-weight: 550;
		padding: 0.25rem 0;
		border-radius: 4px;
	}

	nav .ryhma {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		border: 0;
		background: none;
		font: inherit;
		cursor: pointer;
		-webkit-tap-highlight-color: transparent;
		user-select: none;
	}

	nav .ryhma :global(svg) {
		opacity: 0.6;
		transition: transform 0.2s var(--ease);
	}

	nav .ryhma.auki :global(svg) {
		transform: rotate(180deg);
	}

	nav a:hover,
	nav a.active,
	nav .ryhma:hover,
	nav .ryhma.active,
	nav .ryhma.auki {
		color: var(--snow);
	}

	nav a.active::after,
	nav .ryhma.active::after {
		content: '';
		position: absolute;
		left: 0;
		right: 0;
		bottom: -0.15rem;
		height: 2px;
		border-radius: 2px;
		background: var(--sun);
	}

	.alavalikko {
		position: fixed;
		z-index: 30;
		display: grid;
		min-width: 13rem;
		max-width: min(22rem, calc(100vw - 16px));
		max-height: min(70vh, 32rem);
		overflow-y: auto;
		padding: 0.4rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-2);
		box-shadow: var(--shadow);
		animation: alas 0.14s var(--ease);
	}

	.alavalikko a {
		padding: 0.6rem 0.8rem;
		border-radius: 6px;
		color: var(--frost);
		font-weight: 550;
		overflow-wrap: anywhere;
	}

	.alavalikko a:hover,
	.alavalikko a:focus-visible {
		background: var(--night-3);
		color: var(--snow);
	}

	.alavalikko a.active {
		color: var(--snow);
		box-shadow: inset 3px 0 0 var(--sun);
	}

	@keyframes alas {
		from {
			opacity: 0;
			transform: translateY(-4px);
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.alavalikko {
			animation: none;
		}
	}

	.tools {
		margin-left: auto;
		display: flex;
		align-items: center;
		gap: 0.6rem;
		flex: none;
	}

	.icon-btn {
		display: grid;
		place-items: center;
		width: 2.6rem;
		height: 2.6rem;
		border: 0;
		padding: 0;
		background: none;
		cursor: pointer;
		border-radius: 50%;
		color: var(--frost);
	}

	.icon-btn:hover,
	.icon-btn.active {
		color: var(--snow);
		background: var(--night-2);
	}

	.profile,
	.apps {
		position: relative;
	}

	.who {
		border: 0;
		padding: 0;
		background: none;
		cursor: pointer;
		border-radius: 50%;
		display: grid;
	}

	.who:focus-visible {
		border-radius: 50%;
	}

	.menu {
		position: absolute;
		right: 0;
		top: calc(100% + 0.6rem);
		min-width: 14rem;
		display: grid;
		padding: 0.4rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-2);
		box-shadow: var(--shadow);
	}

	.menu-name {
		padding: 0.5rem 0.75rem 0.6rem;
		color: var(--frost);
		font-size: var(--fs-s);
		border-bottom: 1px solid var(--line);
		margin-bottom: 0.3rem;
	}

	.menu a,
	.menu button {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		padding: 0.6rem 0.75rem;
		border: 0;
		border-radius: 6px;
		background: none;
		text-align: left;
		cursor: pointer;
		font-size: var(--fs-m);
	}

	.menu a:hover,
	.menu button:hover {
		background: var(--night-3);
	}

	/* 0.36.0: linkkikortin oma väri kuvakkeelle. */
	.menu a[style] :global(svg) {
		color: var(--kortti-vari);
	}

	/* Kotiverkon palvelu kodin ulkopuolella: ei linkkiä (26.10.2026). */
	.menu .away {
		display: flex;
		align-items: center;
		gap: 0.7rem;
		padding: 0.6rem 0.75rem;
		font-size: var(--fs-m);
		color: var(--frost);
		cursor: default;
	}

	.menu .away small {
		margin-left: auto;
		padding-left: 0.8rem;
		font-size: var(--fs-s);
		color: var(--mist);
	}

	/* Versio alimpana, pienellä ja erotettuna. */
	.menu .versio {
		margin-top: 0.3rem;
		border-top: 1px solid var(--line);
		border-radius: 0 0 6px 6px;
		font-size: var(--fs-s);
		color: var(--mist);
		justify-content: space-between;
	}

	.menu .versio small {
		font-size: var(--fs-s);
	}

	/* Vikailmoitus ja kehitysidea ylimpänä, erotettuna muista kohdista. */
	.menu .bug {
		border-radius: 6px 6px 0 0;
		color: var(--snow);
	}

	.menu .idea {
		margin-bottom: 0.3rem;
		border-bottom: 1px solid var(--line);
		color: var(--snow);
	}

	.menu .bug :global(svg),
	.menu .idea :global(svg) {
		color: var(--sun);
	}

	@media (max-width: 720px) {
		header {
			gap: 0.9rem;
		}
		.mark :global(.sana) {
			display: none;
		}
	}
</style>
