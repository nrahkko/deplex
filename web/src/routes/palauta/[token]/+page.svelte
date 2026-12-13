<script lang="ts">
	// 0.33.0: salasanan palautuslinkki (vaalea ilme kuten kutsussa). Ylläpitäjä tai palvelimen komento luo linkin;
	// avaaja asettaa uuden salasanan. Linkki toimii kerran ja vuorokauden.
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { t } from '$lib/i18n';
	import { ts } from '$lib/i18n/setup';
	import { api, ApiError } from '$lib/api';
	import { fly } from 'svelte/transition';
	import { cubicOut } from 'svelte/easing';
	import Vaalea from '$lib/components/Vaalea.svelte';
	import { session } from '$lib/session.svelte';

	type Info = { valid: boolean; name: string | null; username: string | null; totp: boolean; appName: string; httpWarning: boolean };
	const token = $derived(page.params.token ?? '');
	let info = $state<Info | null>(null);
	let failed = $state(false);
	let password = $state('');
	let password2 = $state('');
	let busy = $state(false);
	let done = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			info = await api<Info>('GET', `/api/auth/local/reset/${encodeURIComponent(token)}`);
		} catch {
			failed = true;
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
			await api('POST', `/api/auth/local/reset/${encodeURIComponent(token)}`, { password });
			done = true;
		} catch (err) {
			if (err instanceof ApiError) {
				if (err.code === 'conflict') error = ts.reset.invalid;
				else if (err.data && typeof err.data.message === 'string') error = err.data.message;
				else error = `${ts.setup.errors.generic} (${err.code})`;
			} else error = ts.login.errors.network;
		} finally {
			busy = false;
		}
	}
</script>

<Vaalea kieli>
	<div class="sivu">
		<div class="pino" in:fly={{ y: 12, duration: 380, easing: cubicOut }}>
			{#if failed || (info && !info.valid)}
				<div class="icon" aria-hidden="true">
					<svg width="44" height="44" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9" /><path d="M12 7.5v5.5M12 16.5h.01" /></svg>
				</div>
				<h1>{info?.appName ?? session.appName}</h1>
				<p class="lead" data-palautus-vanha>{ts.reset.invalid}</p>
			{:else if !info}
				<div class="hero-spin"><div class="spin" aria-busy="true" aria-label={t.app.loading}></div></div>
			{:else if done}
				<h1>{ts.reset.title}</h1>
				<p class="lead" data-palautus-valmis>{ts.reset.done}</p>
				<a class="cta" href="/login">{ts.reset.toLogin}</a>
			{:else}
				<h1>{ts.reset.title}</h1>
				<p class="lead">{ts.reset.intro(info.name ?? '', info.appName)}</p>
				<form class="lomake" onsubmit={submit}>
					{#if info.username}<input type="text" autocomplete="username" value={info.username} readonly hidden />{/if}
					<label class="f"><span>{ts.invite.password}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password} /></label>
					<label class="f"><span>{ts.invite.password2}</span><input class="big" type="password" required minlength="10" autocomplete="new-password" bind:value={password2} /></label>
					{#if info.totp}<p class="hint" data-palautus-totp>{ts.reset.totpNote}</p>{/if}
					{#if error}<p class="err" role="alert">{error}</p>{/if}
					<button class="cta" type="submit" disabled={busy}>{ts.reset.submit}</button>
				</form>
				{#if info.httpWarning}<p class="hint">{ts.login.httpWarning}</p>{/if}
			{/if}
		</div>
	</div>
</Vaalea>

<style>
	.hero-spin {
		display: grid;
		place-items: center;
		padding-top: 3rem;
	}
	.lomake .cta {
		margin-top: 0.4rem;
	}
</style>
