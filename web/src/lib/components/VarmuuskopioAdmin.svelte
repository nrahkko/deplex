<script lang="ts">
	// 0.33.0 (päätös 13.12.2026): varmuuskopio ylläpidosta. Painike lataa tietokannan ja palvelimen avaimet yhtenä
	// tiedostona; palautus tehdään palvelimen komennolla, koska se korvaa nykyiset tiedot.
	import { onMount } from 'svelte';
	import { api, ApiError } from '$lib/api';
	import { ts } from '$lib/i18n/setup';
	import { login, session } from '$lib/session.svelte';

	const v = ts.varmuus;
	const KOMENNOT = {
		palauta: 'docker exec -i deplex /deplex restore-backup - --yes < deplex-backup.tar.gz',
		kaynnista: 'docker restart deplex',
		ajasta: 'docker exec deplex /deplex backup > deplex-backup-$(date +%F).tar.gz'
	};
	type Tila = { last: string | null; dbBytes: number };
	let tila = $state<Tila | null>(null);
	let busy = $state(false);
	let valmis = $state(false);
	let virhe = $state<string | null>(null);
	let kopioitu = $state<string | null>(null);

	async function lataaTila() {
		try {
			tila = await api<Tila>('GET', '/api/admin/backup');
		} catch {
			tila = null;
		}
	}
	onMount(lataaTila);

	const aika = (iso: string): string => {
		try {
			return new Date(iso).toLocaleString(undefined, { day: 'numeric', month: 'numeric', year: 'numeric', hour: '2-digit', minute: '2-digit' });
		} catch {
			return iso;
		}
	};
	const megat = $derived(tila ? (tila.dbBytes / 1_000_000).toFixed(tila.dbBytes < 10_000_000 ? 1 : 0) : '');

	async function lataa() {
		busy = true;
		valmis = false;
		virhe = null;
		try {
			const res = await fetch('/api/admin/backup', {
				method: 'POST',
				headers: { Accept: 'application/gzip, application/json', ...(session.me?.csrf ? { 'X-CSRF-Token': session.me.csrf } : {}) },
				credentials: 'same-origin'
			});
			if (!res.ok) {
				const data = await res.json().catch(() => null);
				throw new ApiError(res.status, data && typeof data.error === 'string' ? data.error : 'error', data);
			}
			const nimi = /filename="([^"]+)"/.exec(res.headers.get('Content-Disposition') ?? '')?.[1] ?? 'deplex-backup.tar.gz';
			const url = URL.createObjectURL(await res.blob());
			const a = document.createElement('a');
			a.href = url;
			a.download = nimi;
			document.body.appendChild(a);
			a.click();
			a.remove();
			setTimeout(() => URL.revokeObjectURL(url), 60_000);
			valmis = true;
			await lataaTila();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'reauth_required') {
				login(location.pathname + location.search, true);
				return;
			}
			virhe = v.failed;
		} finally {
			busy = false;
		}
	}

	async function kopioi(k: keyof typeof KOMENNOT) {
		try {
			await navigator.clipboard.writeText(KOMENNOT[k]);
			kopioitu = k;
			setTimeout(() => (kopioitu = null), 2000);
		} catch {
			kopioitu = null;
		}
	}
</script>

{#snippet komento(k: keyof typeof KOMENNOT)}
	<div class="komento" data-komento={k}>
		<pre><code>{KOMENNOT[k]}</code></pre>
		<button class="btn small" type="button" onclick={() => kopioi(k)}>{kopioitu === k ? v.copied : v.copy}</button>
	</div>
{/snippet}

<section aria-labelledby="varmuuskopio" class="varmuus" data-varmuuskopio>
	<h2 id="varmuuskopio">{v.title}</h2>
	<p class="muted">{v.lead}</p>
	{#if tila}
		<p data-varmuus-viimeisin={tila.last ?? ''}>
			{tila.last ? v.last(aika(tila.last)) : v.never}
			<span class="muted">{v.size(megat)}</span>
		</p>
	{/if}
	<button class="btn" type="button" onclick={lataa} disabled={busy} data-varmuus-lataa>{busy ? v.busy : v.download}</button>
	{#if valmis}<p class="ok" role="status" data-varmuus-valmis>✓ {v.done}</p>{/if}
	{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}
	<p class="muted small">{v.secret}</p>

	<h3>{v.restoreTitle}</h3>
	<p class="muted">{v.restoreLead}</p>
	{@render komento('palauta')}
	<p class="muted small">{v.restoreAfter}</p>
	{@render komento('kaynnista')}

	<h3>{v.scheduleTitle}</h3>
	<p class="muted">{v.scheduleLead}</p>
	{@render komento('ajasta')}
	<p class="muted small">{v.installer}</p>
</section>

<style>
	.varmuus > .btn {
		justify-self: start;
		width: fit-content;
	}
	.varmuus h3 {
		margin: 1.4rem 0 0.4rem;
		font-size: 1rem;
	}
	.small {
		font-size: 0.85rem;
	}
	.virhe {
		color: var(--danger, #e66);
	}
	.ok {
		color: var(--ok, #6c6);
	}
	.komento {
		display: flex;
		align-items: flex-start;
		gap: 0.5rem;
		margin: 0.4rem 0;
	}
	.komento pre {
		flex: 1;
		min-width: 0;
		margin: 0;
		padding: 0.6rem 0.7rem;
		border-radius: 8px;
		background: color-mix(in srgb, currentColor 8%, transparent);
		white-space: pre-wrap;
		word-break: break-all;
		user-select: all;
	}
</style>
