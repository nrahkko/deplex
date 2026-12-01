<script lang="ts">
	// Television liittäminen (beta.10): televisio näyttää koodin ja QR-koodin, joka avaa tämän
	// sivun koodi valmiina. Hyväksyntä vaatii tuoreen Authentik-kirjautumisen (10 min).
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { ApiError, get, post } from '$lib/api';
	import { t, timeOfDay } from '$lib/i18n';
	import { login, session } from '$lib/session.svelte';

	type View = 'enter' | 'confirm' | 'approved' | 'rejected';

	let view = $state<View>('enter');
	let code = $state('');
	let name = $state('');
	let fresh = $state(false);
	let busy = $state(false);
	let error = $state('');

	function explain(e: unknown): string {
		if (e instanceof ApiError) {
			if (e.status === 404) return t.devices.notFound;
			if (e.status === 409) return t.devices.expired;
			if (e.status === 423) return t.devices.locked(timeOfDay((e.data?.until as string) ?? null));
		}
		return t.app.offline;
	}

	async function find(): Promise<void> {
		error = '';
		const c = code.trim();
		if (!c) return;
		busy = true;
		try {
			const r = await get<{ name: string; expiresIn: number; authFresh: boolean }>(`/api/laite/pariliitos/${encodeURIComponent(c)}`);
			name = r.name;
			fresh = r.authFresh;
			view = 'confirm';
		} catch (e) {
			error = explain(e);
			view = 'enter';
		} finally {
			busy = false;
		}
	}

	function reauth(): void {
		login(`/liita?koodi=${encodeURIComponent(code.trim())}`, true);
	}

	async function decide(approve: boolean): Promise<void> {
		error = '';
		if (approve && !fresh) return reauth();
		busy = true;
		try {
			const r = await post<{ name: string }>('/api/laite/hyvaksy', { code: code.trim(), approve, name });
			name = r.name;
			view = approve ? 'approved' : 'rejected';
			// Koodi pois osoiteriviltä: sivun päivitys ei yritä samaa koodia uudelleen.
			goto('/liita', { replaceState: true, keepFocus: true, noScroll: true });
		} catch (e) {
			if (e instanceof ApiError && e.code === 'reauth_required') return reauth();
			error = explain(e);
			if (e instanceof ApiError && (e.status === 404 || e.status === 409)) view = 'enter';
		} finally {
			busy = false;
		}
	}

	onMount(() => {
		const c = page.url.searchParams.get('koodi');
		if (c) {
			code = c.length === 8 ? `${c.slice(0, 4)}-${c.slice(4)}` : c;
			find();
		}
	});
</script>

<svelte:head>
	<title>{t.devices.pairTitle} – {session.appName}</title>
</svelte:head>

<div class="page pair">
	<h1 class="title-font">{t.devices.pairTitle}</h1>

	{#if error}<p class="notice error" role="alert">{error}</p>{/if}

	{#if view === 'enter'}
		<p class="muted">{t.devices.pairIntro}</p>
		<form
			onsubmit={(e) => {
				e.preventDefault();
				find();
			}}
		>
			<label class="field">
				<span>{t.devices.code}</span>
				<input
					class="input code"
					bind:value={code}
					maxlength="12"
					autocomplete="off"
					autocapitalize="characters"
					spellcheck="false"
					inputmode="text"
					placeholder="ABCD-EFGH"
					required
				/>
			</label>
			<button class="btn primary" type="submit" disabled={busy}>{t.devices.find}</button>
		</form>
	{:else if view === 'confirm'}
		<h2>{t.devices.confirmTitle}</h2>
		<p>{t.devices.confirmIntro(name)}</p>
		<label class="field">
			<span>{t.devices.name}</span>
			<input class="input" bind:value={name} maxlength="40" autocomplete="off" />
		</label>
		{#if !fresh}<p class="notice">{t.devices.reauthNote}</p>{/if}
		<div class="row">
			<button class="btn primary" type="button" disabled={busy} onclick={() => decide(true)}>
				{fresh ? t.devices.approve : t.devices.reauth}
			</button>
			<button class="btn quiet" type="button" disabled={busy} onclick={() => decide(false)}>{t.devices.reject}</button>
		</div>
	{:else if view === 'approved'}
		<p class="notice" role="status">{t.devices.approved(name)}</p>
		<a class="btn" href="/">{t.devices.back}</a>
	{:else}
		<p class="notice" role="status">{t.devices.rejected}</p>
		<a class="btn" href="/">{t.devices.back}</a>
	{/if}
</div>

<style>
	.pair {
		padding-top: 6.4rem;
		max-width: 30rem;
		display: grid;
		gap: 1.2rem;
		align-content: start;
	}

	h1 {
		font-size: var(--fs-2xl);
	}

	h2 {
		font-size: var(--fs-l);
	}

	form {
		display: grid;
		gap: 1rem;
	}

	.code {
		font-size: 1.5rem;
		letter-spacing: 0.12em;
		text-transform: uppercase;
		font-variant-numeric: tabular-nums;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
	}

	a.btn {
		justify-self: start;
	}
</style>
