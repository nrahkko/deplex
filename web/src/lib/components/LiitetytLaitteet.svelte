<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, del, get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import { login } from '$lib/session.svelte';
	import type { LiitettyLaite } from '$lib/types';

	// beta.52 (päätös 9.11.2026, P-KIOSKI2 A): pääkäyttäjän Liitetyt laitteet. Kaikkien tilien televisiot.
	// Toimii myös kodin ja meshin ulkopuolella (/api/liitetyt, ei /api/admin), joten muutokset vaativat
	// tuoreen Authentik-kirjautumisen; lista näkyy ilman.

	type Vastaus = { devices: LiitettyLaite[]; authFresh: boolean; kioskiVirittimet: { kaytossa: number; enintaan: number } };

	/** `versio` kasvaa, kun oma Laitteet-lista muuttui; `onmuutos` kertoo omista muutoksista sille. */
	let { versio = 0, onmuutos }: { versio?: number; onmuutos?: () => void } = $props();

	let tila = $state<Vastaus | null>(null);
	let virhe = $state('');
	let busy = $state(false);
	let viesti = $state('');

	async function lataa(): Promise<void> {
		try {
			tila = await get<Vastaus>('/api/liitetyt');
			virhe = '';
		} catch {
			virhe = t.app.offline;
		}
	}

	onMount(lataa);

	let nahty = 0;
	$effect(() => {
		if (versio !== nahty) {
			nahty = versio;
			lataa();
		}
	});

	function pvm(iso: string): string {
		return new Date(iso).toLocaleDateString(dateLocale, { day: 'numeric', month: 'numeric', year: 'numeric' });
	}

	function uudelleen(): void {
		login('/asetukset?osio=profiilit#liitetyt', true);
	}

	async function tee(fn: () => Promise<unknown>, onnistui: string): Promise<void> {
		if (!tila?.authFresh) return uudelleen();
		busy = true;
		viesti = '';
		try {
			await fn();
			viesti = onnistui;
			await lataa();
			onmuutos?.();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'reauth_required') return uudelleen();
			viesti = e instanceof ApiError && typeof e.data?.message === 'string' ? (e.data.message as string) : t.app.offline;
		} finally {
			busy = false;
		}
	}

	function kioski(d: LiitettyLaite, paalla: boolean): void {
		if (paalla && !confirm(t.devices.kioskConfirm(d.name))) return;
		tee(() => post(`/api/liitetyt/${d.id}/kioski`, { paalla }), paalla ? t.devices.kioskOnDone(d.name) : t.devices.kioskOffDone(d.name));
	}

	function poista(d: LiitettyLaite): void {
		if (!confirm(t.devices.connectedRemoveConfirm(d.name, d.account ?? '–'))) return;
		tee(() => del(`/api/liitetyt/${d.id}`), t.devices.removed);
	}
</script>

<section aria-labelledby="liitetyt" data-liitetyt>
	<h2 id="liitetyt">{t.devices.connectedTitle}</h2>
	<p class="muted">{t.devices.connectedIntro}</p>
	{#if virhe}
		<p class="muted">{virhe}</p>
	{:else if tila === null}
		<p class="muted">{t.app.loading}</p>
	{:else}
		<p class="muted small" data-virittimet>{t.devices.kioskTuners(tila.kioskiVirittimet.kaytossa, tila.kioskiVirittimet.enintaan)}</p>
		{#if !tila.authFresh}
			<p class="notice">{t.devices.connectedReauth} <button class="btn quiet" type="button" onclick={uudelleen}>{t.devices.reauth}</button></p>
		{/if}
		{#if tila.devices.length === 0}
			<p class="muted">{t.devices.none}</p>
		{:else}
			<ul>
				{#each tila.devices as d (d.id)}
					<li data-liitetty={d.id}>
						<p>
							<strong>{d.name}</strong>
							{#if d.kioski}<span class="badge">{t.devices.kioskBadge}</span>{/if}
							{#if d.vieras}<span class="badge">{t.devices.guestBadge}</span>{/if}
							<br /><span class="muted">{d.account ?? '–'} · {t.devices.lastSeen(pvm(d.lastSeenAt))}{#if d.tvVersio} · {t.devices.tvVersion(d.tvVersio)}{/if}</span>
						</p>
						<span class="toiminnot">
							{#if d.kioski}
								<button class="btn quiet" type="button" disabled={busy} onclick={() => kioski(d, false)}>{t.devices.kioskOff}</button>
							{:else if d.kioskiMahdollinen}
								<button class="btn quiet" type="button" disabled={busy} onclick={() => kioski(d, true)}>{t.devices.kioskOn}</button>
							{/if}
							<button class="btn quiet" type="button" disabled={busy} onclick={() => poista(d)}>{t.devices.remove}</button>
						</span>
					</li>
				{/each}
			</ul>
		{/if}
		{#if viesti}<p class="muted" role="status">{viesti}</p>{/if}
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 0.8rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.6rem;
	}

	li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 0.6rem;
		min-width: 0;
	}

	li p {
		margin: 0;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	.badge {
		display: inline-block;
		margin-left: 0.4rem;
		padding: 0 0.45rem;
		border: 1px solid var(--line);
		border-radius: 0.6rem;
		color: var(--snow);
		font-size: var(--fs-s);
	}

	.toiminnot {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
	}

	.small {
		font-size: var(--fs-s);
	}
</style>
