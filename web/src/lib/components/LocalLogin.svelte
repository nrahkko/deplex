<script lang="ts">
	// Paikallinen kirjautuminen (J3): käyttäjätunnus tai sähköposti + salasana (+ TOTP). Vaalea ilme (Vaalea.svelte). `reauth` = tuore tunnistus
	// nykyiselle istunnolle (PIN:n ohitus, laitteen hyväksyntä, ylläpito).
	import { ts } from '$lib/i18n/setup';
	import { api, ApiError } from '$lib/api';
	import { session } from '$lib/session.svelte';

	let {
		next = '/',
		reauth = false,
		ondone
	}: { next?: string; reauth?: boolean; ondone?: () => void } = $props();

	let email = $state('');
	let password = $state('');
	let code = $state('');
	let needCode = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	function fmtTime(iso: string): string {
		try {
			return new Date(iso).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
		} catch {
			return iso;
		}
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			if (reauth) {
				await api('POST', '/api/auth/local/reauth', { password, code: needCode ? code : undefined });
				await session.refresh();
				ondone?.();
			} else {
				const res = await api<{ ok: boolean; next: string }>('POST', '/api/auth/local/login', {
					user: email,
					password,
					code: needCode ? code : undefined,
					next
				});
				location.href = res.next || '/';
			}
		} catch (err) {
			if (err instanceof ApiError) {
				if (err.code === 'totp_required') {
					needCode = true;
					error = null;
				} else if (err.code === 'locked' && err.data && typeof err.data.until === 'string') {
					error = ts.login.errors.locked(fmtTime(err.data.until));
				} else {
					const known = ts.login.errors as Record<string, unknown>;
					error = typeof known[err.code] === 'string' ? (known[err.code] as string) : ts.login.errors.invalid_credentials;
				}
			} else {
				error = ts.login.errors.network;
			}
		} finally {
			busy = false;
		}
	}
</script>

<form class="lomake" onsubmit={submit}>
	{#if !reauth}
		<label class="f">
			<span>{ts.login.user}</span>
			<input class="big" type="text" name="user" autocomplete="username" autocapitalize="none" spellcheck="false" required bind:value={email} />
		</label>
	{/if}
	<label class="f">
		<span>{ts.login.password}</span>
		<input class="big" type="password" name="password" autocomplete="current-password" required bind:value={password} />
	</label>
	{#if needCode}
		<label class="f">
			<span>{ts.login.code}</span>
			<input class="big" type="text" name="code" inputmode="numeric" autocomplete="one-time-code" pattern="[0-9 ]*" maxlength="7" bind:value={code} />
			<small class="hint">{ts.login.codeHint}</small>
		</label>
	{/if}
	{#if error}
		<p class="err" role="alert">{error}</p>
	{/if}
	<button class="cta" type="submit" disabled={busy}>{reauth ? ts.account.confirm : ts.login.submit}</button>
	{#if !reauth}<p class="hint unohtui" data-unohtui>{ts.login.forgot}</p>{/if}
</form>

<style>
	.lomake .cta {
		margin-top: 0.4rem;
	}
	.unohtui {
		text-align: center;
		margin: 0;
	}
</style>
