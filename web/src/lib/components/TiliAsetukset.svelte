<script lang="ts">
	// Asetukset → Profiilit ja laitteet → Tili (J3): paikallisen tilin salasana ja TOTP. OIDC-tilille vain
	// ilmoitus, että asetukset ovat kirjautumispalvelimella.
	import { onMount } from 'svelte';
	import QRCode from 'qrcode';
	import { ts } from '$lib/i18n/setup';
	import { api, ApiError } from '$lib/api';
	import { login, session } from '$lib/session.svelte';

	type Status = { local: boolean; username?: string | null; email?: string | null; totpEnabled?: boolean };
	let status = $state<Status | null>(null);
	let msg = $state<string | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);

	// Salasanan vaihto
	let pwOpen = $state(false);
	let current = $state('');
	let next1 = $state('');
	let next2 = $state('');

	// TOTP
	let totpSetup = $state<{ secret: string; uri: string; svg: string } | null>(null);
	let code = $state('');
	let disableOpen = $state(false);
	let disablePw = $state('');

	async function load() {
		try {
			status = await api<Status>('GET', '/api/auth/local/status');
		} catch {
			status = { local: false };
		}
	}
	onMount(load);

	function fail(e: unknown) {
		if (e instanceof ApiError) {
			if (e.code === 'reauth_required') {
				login(location.pathname + location.search, true);
				return;
			}
			const known = ts.login.errors as Record<string, unknown>;
			error = typeof known[e.code] === 'string' ? (known[e.code] as string) : `${ts.setup.errors.generic} (${e.code})`;
		} else error = ts.login.errors.network;
	}

	async function changePassword(e: SubmitEvent) {
		e.preventDefault();
		if (next1 !== next2) {
			error = ts.account.mismatch;
			return;
		}
		busy = true;
		error = msg = null;
		try {
			await api('POST', '/api/auth/local/password', { current, new: next1 });
			msg = ts.account.changed;
			pwOpen = false;
			current = next1 = next2 = '';
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function startTotp() {
		busy = true;
		error = msg = null;
		try {
			const r = await api<{ secret: string; uri: string }>('POST', '/api/auth/local/totp/setup');
			const svg = await QRCode.toString(r.uri, { type: 'svg', margin: 1, width: 192 });
			totpSetup = { ...r, svg };
			code = '';
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function confirmTotp(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			await api('POST', '/api/auth/local/totp/confirm', { code });
			totpSetup = null;
			msg = ts.account.enabled;
			await load();
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function disableTotp(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			await api('POST', '/api/auth/local/totp/disable', { password: disablePw });
			disableOpen = false;
			disablePw = '';
			msg = ts.account.disabled;
			await load();
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}
</script>

<section aria-labelledby="oma-tili" data-oma-tili>
	<h2 id="oma-tili">{ts.account.title}</h2>
	{#if !status}
		<p class="muted">…</p>
	{:else if !status.local}
		<p class="muted">{ts.account.oidcManaged}</p>
	{:else}
		<p class="muted">{ts.account.intro}</p>
		{#if msg}<p class="notice" role="status">{msg}</p>{/if}
		{#if error}<p class="notice error" role="alert">{error}</p>{/if}

		<dl class="facts">
			<dt>{ts.account.username}</dt><dd>{status.username ?? ''}</dd>
			{#if status.email}<dt>{ts.account.email}</dt><dd>{status.email}</dd>{/if}
			<dt>{ts.account.totp}</dt><dd>{status.totpEnabled ? ts.account.totpOn : ts.account.totpOff}</dd>
		</dl>

		{#if pwOpen}
			<form class="form" onsubmit={changePassword}>
				<label class="field"><span>{ts.account.current}</span><input type="password" autocomplete="current-password" required bind:value={current} /></label>
				<label class="field"><span>{ts.account.new}</span><input type="password" autocomplete="new-password" minlength="10" required bind:value={next1} /></label>
				<label class="field"><span>{ts.account.new2}</span><input type="password" autocomplete="new-password" minlength="10" required bind:value={next2} /></label>
				<div class="row">
					<button class="btn quiet" type="button" onclick={() => (pwOpen = false)}>{ts.account.cancel}</button>
					<button class="btn primary" type="submit" disabled={busy}>{ts.account.changePassword}</button>
				</div>
			</form>
		{:else if totpSetup}
			<form class="form" onsubmit={confirmTotp}>
				<p class="muted">{ts.account.scan}</p>
				<div class="qr" aria-hidden="true">{@html totpSetup.svg}</div>
				<p class="key"><span class="muted">{ts.account.key}:</span> <code>{totpSetup.secret.replace(/(.{4})/g, '$1 ').trim()}</code></p>
				<label class="field"><span>{ts.account.code}</span><input type="text" inputmode="numeric" autocomplete="one-time-code" pattern="[0-9 ]*" maxlength="7" required bind:value={code} /></label>
				<div class="row">
					<button class="btn quiet" type="button" onclick={() => (totpSetup = null)}>{ts.account.cancel}</button>
					<button class="btn primary" type="submit" disabled={busy}>{ts.account.confirm}</button>
				</div>
			</form>
		{:else if disableOpen}
			<form class="form" onsubmit={disableTotp}>
				<p class="muted">{ts.account.disableConfirm}</p>
				<label class="field"><span>{ts.account.password}</span><input type="password" autocomplete="current-password" required bind:value={disablePw} /></label>
				<div class="row">
					<button class="btn quiet" type="button" onclick={() => (disableOpen = false)}>{ts.account.cancel}</button>
					<button class="btn danger" type="submit" disabled={busy}>{ts.account.disable}</button>
				</div>
			</form>
		{:else}
			<div class="row">
				<button class="btn" type="button" onclick={() => (pwOpen = true)}>{ts.account.changePassword}</button>
				{#if status.totpEnabled}
					<button class="btn quiet" type="button" onclick={() => (disableOpen = true)}>{ts.account.disable}</button>
				{:else}
					<button class="btn" type="button" disabled={busy} onclick={startTotp}>{ts.account.enable}</button>
				{/if}
			</div>
		{/if}
	{/if}
</section>

<style>
	.facts {
		display: grid;
		grid-template-columns: max-content 1fr;
		gap: 0.3rem 1.2rem;
		margin: 0 0 1rem;
	}
	.facts dt {
		color: var(--mist);
	}
	.facts dd {
		margin: 0;
	}
	.form {
		display: grid;
		gap: 0.8rem;
		max-width: 24rem;
	}
	.row {
		display: flex;
		gap: 0.6rem;
		flex-wrap: wrap;
	}
	.qr {
		width: 12rem;
		background: #fff;
		border-radius: 0.5rem;
		padding: 0.4rem;
	}
	.qr :global(svg) {
		display: block;
		width: 100%;
		height: auto;
	}
	.key code {
		font-size: var(--fs-s);
		letter-spacing: 0.05em;
	}
</style>
