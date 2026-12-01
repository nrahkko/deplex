<script lang="ts">
	// Kutsulinkki (J3, vaalea ilme): kutsuttu valitsee käyttäjätunnuksen ja salasanan, tili ja pääprofiili syntyvät, kirjautuminen tapahtuu heti.
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { t } from '$lib/i18n';
	import { ts } from '$lib/i18n/setup';
	import { api, ApiError } from '$lib/api';
	import { fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import Vaalea from '$lib/components/Vaalea.svelte';
	import { session } from '$lib/session.svelte';

	type Info = { valid: boolean; name: string; email: string | null; appName: string; httpWarning: boolean };
	const token = $derived(page.params.token ?? '');
	let info = $state<Info | null>(null);
	let notFound = $state(false);
	let username = $state('');
	let email = $state('');
	let password = $state('');
	let password2 = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			info = await api<Info>('GET', `/api/invite/${encodeURIComponent(token)}`);
			email = info.email ?? '';
		} catch {
			notFound = true;
		}
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (password !== password2) {
			error = ts.setup.admin.mismatch;
			return;
		}
		busy = true;
		error = null;
		try {
			await api('POST', `/api/invite/${encodeURIComponent(token)}/accept`, { username, email: info?.email ? undefined : email || undefined, password });
			await session.loadMethods();
			location.href = '/';
		} catch (err) {
			if (err instanceof ApiError) {
				if (err.code === 'conflict' && err.data?.message === 'email_in_use') error = ts.invite.emailInUse;
				else if (err.code === 'conflict' && err.data?.message === 'username_in_use') error = ts.invite.usernameInUse;
				else if (err.code === 'conflict') error = ts.invite.invalid;
				else if (err.data && typeof err.data.message === 'string') error = err.data.message;
				else error = `${ts.setup.errors.generic} (${err.code})`;
			} else error = ts.login.errors.network;
		} finally {
			busy = false;
		}
	}
</script>

<Vaalea kieli>
	<main class="sivu">
		<div class="pino" in:fly={{ y: 12, duration: 380, easing: cubicOut }}>
			{#if notFound || (info && !info.valid)}
				<div class="icon" aria-hidden="true">
					<svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9" /><path d="M12 7.5v5.5M12 16.5h.01" /></svg>
				</div>
				<h1>{info?.appName ?? session.appName}</h1>
				<p class="lead">{notFound ? ts.invite.notFound : ts.invite.invalid}</p>
			{:else if !info}
				<div class="hero-spin"><div class="spin" aria-busy="true" aria-label={t.app.loading}></div></div>
			{:else}
				<div class="icon" aria-hidden="true">
					<svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="10" cy="8" r="4" /><path d="M2.5 21a7.5 7.5 0 0 1 15 0" /><path d="M19 8v6M16 11h6" /></svg>
				</div>
				<h1>{ts.invite.title}</h1>
				<p class="lead">{ts.invite.intro(info.name, info.appName)}</p>
				<form class="lomake" onsubmit={submit}>
					<label class="f"><span>{ts.invite.username}</span><input class="big" type="text" required minlength="3" maxlength="32" pattern="[A-Za-z0-9._\-]+" autocomplete="username" autocapitalize="none" spellcheck="false" bind:value={username} /></label>
					<p class="hint tunnusvihje">{ts.login.usernameHint}</p>
					<label class="f"><span>{ts.invite.password}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password} /></label>
					<label class="f"><span>{ts.invite.password2}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password2} /></label>
					<label class="f"><span>{ts.invite.email}</span><input class="big" type="email" autocomplete="email" bind:value={email} readonly={!!info.email} /></label>
					{#if error}<p class="err" role="alert">{error}</p>{/if}
					<button class="cta" type="submit" disabled={busy}>{ts.invite.submit}</button>
				</form>
				{#if info.httpWarning}<p class="hint">{ts.login.httpWarning}</p>{/if}
			{/if}
		</div>
	</main>
</Vaalea>

<style>
	.hero-spin {
		display: grid;
		place-items: center;
		padding-top: 3rem;
	}
	.tunnusvihje {
		margin-top: -0.4rem;
		padding-left: 0.25rem;
	}
	.lomake .cta {
		margin-top: 0.4rem;
	}
</style>
