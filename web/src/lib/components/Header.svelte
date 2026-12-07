<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { del, post } from '$lib/api';
	import { bugReport } from '$lib/bugreport.svelte';
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import { livetv } from '$lib/livetv.svelte';
	import { music } from '$lib/music.svelte';
	import { radiopaja } from '$lib/radiopaja.svelte';
	import { session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';
	import Avatar from './Avatar.svelte';
	import Icon from './Icon.svelte';
	import YksityinenPin from './YksityinenPin.svelte';
	import { get } from '$lib/api';
	import { tk } from '$lib/i18n/kirjastot';
	import { ti } from '$lib/i18n/idea';
	import { vaihdaYksityinen, yksityinen } from '$lib/yksityinen.svelte';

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

	function onScroll() {
		scrolled = window.scrollY > 24;
	}

	function onDocClick(e: MouseEvent) {
		if (menuOpen && menuEl && !menuEl.contains(e.target as Node)) menuOpen = false;
		if (appsOpen && appsEl && !appsEl.contains(e.target as Node)) appsOpen = false;
	}

	async function switchProfile() {
		menuOpen = false;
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

<svelte:window onscroll={onScroll} onclick={onDocClick} />

<header class:scrolled>
	<a class="skip" href="#sisalto" data-nav="ohita">{t.nav.skip}</a>
	<a class="mark title-font" href="/">{session.appName}</a>
	<nav aria-label={t.nav.menu}>
		<a href="/" class:active={path === '/'}>{t.nav.home}</a>
		{#each catalog.libraries as lib (lib.id)}
			{#if lib.radio}
				<a href="/radiopaja" class:active={path === '/radiopaja'} data-nav-radiopaja>{lib.name}</a>
			{:else}
				<a href={`/kirjasto/${lib.id}`} class:active={path === `/kirjasto/${lib.id}`}>{lib.name}</a>
			{/if}
		{/each}
		{#if livetv.enabled && !yksityinen.paalla}
			<a href="/tv" class:active={path === '/tv'}>{t.livetv.nav}</a>
		{/if}
		<!-- 1.10: Kuvat (Immich), kun tilillä on avain ja profiilille on kuvia. -->
		{#if session.me?.kuvat?.nakyy}
			<a href="/kuvat" class:active={path === '/kuvat'} data-nav-kuvat>{t.kuvat.nav}</a>
		{/if}
	</nav>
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
									<Icon name={APP_ICONS[m.id] ?? 'grid'} />{m.label}<small>{t.services.homeOnlyShort}</small>
								</span>
							{:else}
								<a role="menuitem" href={m.url} rel="noopener"><Icon name={APP_ICONS[m.id] ?? 'grid'} />{m.label}</a>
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
						<a role="menuitem" href="/asetukset" onclick={() => (menuOpen = false)}><Icon name="settings" />{t.nav.settings}</a>
						<!-- beta.59: ylläpito omana näkymänään (ylläpitäjän pääprofiili). -->
						{#if session.me?.account.isAdmin && session.me.kind !== 'laite' && session.me.profile?.kind === 'owner'}
							<a role="menuitem" href="/yllapito" onclick={() => (menuOpen = false)} data-valikko-yllapito><Icon name="grid" />{t.asetukset.yllapito}</a>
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
		font-size: var(--fs-xl);
		font-weight: 600;
		letter-spacing: -0.015em;
		flex: none;
		border-radius: 4px;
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

	nav a {
		position: relative;
		white-space: nowrap;
		color: var(--frost);
		font-weight: 550;
		padding: 0.25rem 0;
		border-radius: 4px;
	}

	nav a:hover,
	nav a.active {
		color: var(--snow);
	}

	nav a.active::after {
		content: '';
		position: absolute;
		left: 0;
		right: 0;
		bottom: -0.15rem;
		height: 2px;
		border-radius: 2px;
		background: var(--sun);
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
		.mark {
			font-size: var(--fs-l);
		}
	}
</style>
