<script lang="ts">
	// Asetukset → Ylläpito → Perhe (J3): kutsulinkit paikallisille tileille ja tilien lista.
	import { onMount } from 'svelte';
	import { ts } from '$lib/i18n/setup';
	import { api, ApiError } from '$lib/api';
	import { login, session } from '$lib/session.svelte';

	type Invite = { id: string; name: string; email: string | null; roles: string[]; createdAt: string; expiresAt: string; usedAt: string | null };
	type Account = { id: string; displayName: string; username: string | null; email: string | null; authKind: 'oidc' | 'local'; roles: string[]; totpEnabled: boolean; profiles: number; lastLoginAt: string | null };

	let invites = $state<Invite[]>([]);
	let accounts = $state<Account[]>([]);
	let oidc = $state(false);
	let name = $state('');
	let email = $state('');
	let admin = $state(false);
	let link = $state<string | null>(null);
	// 0.33.0: salasanan palautuslinkki paikalliselle tilille (näytetään vain kerran, tilin rivin alla).
	let reset = $state<{ id: string; url: string; copied: boolean } | null>(null);
	let copied = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	function fmt(iso: string): string {
		try {
			return new Date(iso).toLocaleDateString(undefined, { day: 'numeric', month: 'numeric', year: 'numeric' });
		} catch {
			return iso;
		}
	}

	async function load() {
		try {
			const r = await api<{ invites: Invite[]; accounts: Account[]; oidc: boolean }>('GET', '/api/admin/invites');
			invites = r.invites.filter((i) => !i.usedAt);
			accounts = r.accounts;
			oidc = r.oidc;
		} catch (err) {
			fail(err);
		}
	}
	onMount(load);

	function fail(e: unknown) {
		if (e instanceof ApiError) {
			if (e.code === 'reauth_required') {
				login(location.pathname + location.search, true);
				return;
			}
			error = `${ts.setup.errors.generic} (${e.code}${e.data && typeof e.data.message === 'string' ? ': ' + e.data.message : ''})`;
		} else error = ts.login.errors.network;
	}

	async function create(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		link = null;
		copied = false;
		try {
			const r = await api<{ url: string }>('POST', '/api/admin/invites', { name, email: email || undefined, admin });
			link = r.url;
			name = email = '';
			admin = false;
			await load();
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function resetLink(a: Account) {
		busy = true;
		error = null;
		reset = null;
		try {
			const r = await api<{ url: string }>('POST', `/api/admin/accounts/${a.id}/reset-link`, {});
			reset = { id: a.id, url: r.url, copied: false };
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function copyReset() {
		if (!reset) return;
		try {
			await navigator.clipboard.writeText(reset.url);
			reset.copied = true;
		} catch {
			// leikepöytä ei käytössä (http): linkin voi valita käsin
		}
	}

	async function copy() {
		if (!link) return;
		try {
			await navigator.clipboard.writeText(link);
			copied = true;
		} catch {
			/* käyttäjä voi valita tekstin itse */
		}
	}

	async function revoke(i: Invite) {
		busy = true;
		try {
			await api('DELETE', `/api/admin/invites/${i.id}`);
			await load();
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}

	async function removeAccount(a: Account) {
		if (!confirm(ts.family.removeConfirm(a.displayName))) return;
		busy = true;
		try {
			await api('DELETE', `/api/admin/accounts/${a.id}`);
			await load();
		} catch (err) {
			fail(err);
		} finally {
			busy = false;
		}
	}
</script>

<section aria-labelledby="perhe">
	<h2 id="perhe">{ts.osat.kutsut}</h2>
	<p class="muted">{ts.family.intro}</p>
	{#if oidc}<p class="muted">{ts.family.oidcNote}</p>{/if}
	{#if error}<p class="notice error" role="alert">{error}</p>{/if}

	<form class="form" onsubmit={create}>
		<label class="field"><span>{ts.family.name}</span><input type="text" required maxlength="40" bind:value={name} /></label>
		<label class="field"><span>{ts.family.email}</span><input type="email" bind:value={email} /></label>
		<label class="check"><input type="checkbox" bind:checked={admin} /> {ts.family.admin}</label>
		<div class="row"><button class="btn primary" type="submit" disabled={busy}>{ts.family.create}</button></div>
	</form>

	{#if link}
		<div class="panel">
			<p class="muted">{ts.family.link}</p>
			<p class="link"><code>{link}</code></p>
			<div class="row">
				<button class="btn" type="button" onclick={copy}>{copied ? ts.family.copied : ts.family.copy}</button>
			</div>
			<p class="muted small">{ts.family.linkNote}</p>
		</div>
	{/if}

	<h3>{ts.family.pending}</h3>
	{#if invites.length === 0}
		<p class="muted">{ts.family.none}</p>
	{:else}
		<ul class="list">
			{#each invites as i (i.id)}
				<li>
					<p class="pname"><strong>{i.name}</strong>{#if i.roles.includes('admin')} · {ts.family.admin}{/if}<br /><span class="muted">{i.email ?? ''} {ts.family.expires(fmt(i.expiresAt))}</span></p>
					<button class="btn quiet" type="button" disabled={busy} onclick={() => revoke(i)}>{ts.family.revoke}</button>
				</li>
			{/each}
		</ul>
	{/if}

	<h3>{ts.family.accounts}</h3>
	<ul class="list">
		{#each accounts as a (a.id)}
			<li>
				<p class="pname">
					<strong>{a.displayName}</strong>{#if a.roles.includes('admin')} · {ts.family.admin}{/if}{#if a.id === session.me?.ownerId || a.displayName === session.me?.account.name} <span class="muted">({ts.family.you})</span>{/if}<br />
					<span class="muted">{a.username ?? a.email ?? ''} · {a.authKind === 'local' ? ts.family.local : ts.family.oidc}{#if a.totpEnabled} · 2FA{/if} · {ts.family.profiles(a.profiles)} · {a.lastLoginAt ? ts.family.lastLogin(fmt(a.lastLoginAt)) : ts.family.never}</span>
				</p>
				<span class="toimet">
					{#if a.authKind === 'local'}
						<button class="btn quiet" type="button" disabled={busy} onclick={() => resetLink(a)} data-palautuslinkki={a.username ?? a.id}>{ts.family.resetLink}</button>
					{/if}
					{#if a.displayName !== session.me?.account.name}
						<button class="btn quiet danger" type="button" disabled={busy} onclick={() => removeAccount(a)}>{ts.family.remove}</button>
					{/if}
				</span>
				{#if reset?.id === a.id}
					<div class="panel palautus" data-palautuspaneeli>
						<p class="muted">{ts.family.resetFor(a.displayName)}</p>
						<p class="link"><code>{reset.url}</code></p>
						<div class="row"><button class="btn" type="button" onclick={copyReset}>{reset.copied ? ts.family.copied : ts.family.copy}</button></div>
						<p class="muted small">{ts.family.resetNote}</p>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
</section>

<style>
	.toimet {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		justify-content: flex-end;
	}
	.list li:has(.palautus) {
		flex-wrap: wrap;
	}
	.palautus {
		flex-basis: 100%;
	}
	.form {
		display: grid;
		gap: 0.8rem;
		max-width: 24rem;
		margin-bottom: 1rem;
	}
	.check {
		display: flex;
		gap: 0.5rem;
		align-items: center;
	}
	.row {
		display: flex;
		gap: 0.6rem;
		flex-wrap: wrap;
	}
	.panel {
		border: 1px solid color-mix(in oklab, var(--mist) 30%, transparent);
		border-radius: 0.8rem;
		padding: 0.9rem 1rem;
		display: grid;
		gap: 0.5rem;
		margin-bottom: 1rem;
	}
	.link code {
		word-break: break-all;
		font-size: var(--fs-s);
	}
	.small {
		font-size: var(--fs-s);
	}
	h3 {
		margin: 1.2rem 0 0.5rem;
		font-size: 1.05rem;
	}
	.list {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.5rem;
	}
	.list li {
		display: flex;
		gap: 0.8rem;
		align-items: center;
		justify-content: space-between;
		padding: 0.6rem 0.8rem;
		border: 1px solid color-mix(in oklab, var(--mist) 20%, transparent);
		border-radius: 0.7rem;
	}
	.pname {
		margin: 0;
	}
</style>
