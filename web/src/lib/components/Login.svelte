<script lang="ts">
	// Kirjautumisruutu (J3, vaalea ilme kuten käyttöönotto). Näytetään sovelluksen kehyksessä, kun istuntoa
	// ei ole, ja sivulla /login (ydin ohjaa sinne /auth/login-polulta). `reauth` = tuore tunnistus
	// nykyiselle istunnolle; `offline` = palvelin ei vastaa.
	import { onMount } from 'svelte';
	import { fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import { t } from '$lib/i18n';
	import { ts } from '$lib/i18n/setup';
	import LocalLogin from './LocalLogin.svelte';
	import Vaalea from './Vaalea.svelte';
	import { login, session } from '$lib/session.svelte';

	let {
		offline = false,
		next,
		reauth = false,
		ondone
	}: { offline?: boolean; next?: string; reauth?: boolean; ondone?: () => void } = $props();

	const methods = $derived(session.methods);
	const target = $derived(next ?? location.pathname + location.search);

	onMount(() => {
		if (!session.methods) session.loadMethods();
	});
</script>

<Vaalea kieli>
	<main class="sivu">
		<div class="pino" in:fly={{ y: 12, duration: 380, easing: cubicOut }}>
			{#if offline}
				<div class="icon" aria-hidden="true">
					<svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M2 8.5a15 15 0 0 1 20 0M5 12a10 10 0 0 1 14 0M8.5 15.5a5 5 0 0 1 7 0" /><circle cx="12" cy="19" r="1" /><path d="M3 3l18 18" /></svg>
				</div>
				<h1>{t.app.offline}</h1>
				<p class="lead">{session.appName}</p>
				<button class="cta" type="button" onclick={() => location.reload()}>{t.app.retry}</button>
			{:else if reauth}
				<div class="icon" aria-hidden="true">
					<svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="10" width="16" height="11" rx="2" /><path d="M8 10V7a4 4 0 0 1 8 0v3" /></svg>
				</div>
				<h1>{ts.login.reauthTitle}</h1>
				<p class="lead">{ts.login.reauthNote}</p>
				{#if methods && !methods.local && methods.oidc}
					<button class="cta" type="button" onclick={() => login(target, true, 'oidc')}>{ts.login.oidc}</button>
				{:else}
					<LocalLogin next={target} reauth {ondone} />
				{/if}
			{:else}
				<div class="icon" aria-hidden="true">
					<!-- Deplexin merkki: tunturi -->
					<svg width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 19.5l6.5-10 4 5.5 2.5-3.5 6 8z" /><path d="M7.4 12l1.6 1.4 1.4-1.2" /></svg>
				</div>
				<h1>{session.appName}</h1>
				<p class="lead">{t.app.tagline}</p>
				{#if methods?.local}
					<LocalLogin next={target} />
					{#if methods.oidc}
						<p class="tai">{ts.login.or}</p>
						<button class="link" type="button" onclick={() => login(target, false, 'oidc')}>{ts.login.oidc}</button>
					{/if}
				{:else}
					<button class="cta" type="button" onclick={() => login(target)}>{t.app.login}</button>
					{#if methods?.oidc}<p class="hint">{t.app.loginNote}</p>{/if}
				{/if}
				{#if methods?.httpWarning}<p class="hint">{ts.login.httpWarning}</p>{/if}
			{/if}
		</div>
	</main>
</Vaalea>

<style>
	.pino .cta {
		margin-top: 0.4rem;
	}
</style>
