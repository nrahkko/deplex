<script lang="ts">
	import { onMount } from 'svelte';
	import { del, get } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// 1.14.0 (Niila 8.12.2026, A ja ok): matkaversiot offline-katseluun. Ylläpitäjä näkee jonon, käytön ja rajan
	// sekä voi poistaa version (kesken oleva perutaan). Lataaminen puhelimeen tulee sovellukseen 1.15:ssä.

	type Versio = {
		avain: string;
		nimi: string;
		tila: 'jonossa' | 'tekeilla' | 'valmis' | 'virhe';
		tapa: 'kopio' | 'muunnos';
		edistys: number;
		koko: number | null;
		syy: string | null;
		luotu: string;
		kaytetty: string | null;
		pyytaja?: string | null;
		tekstit: unknown[];
	};
	type Tila = { kaytossa: boolean; tekijaElossa?: boolean; kaytetty?: number; raja?: number; paivat?: number; versiot?: Versio[] };

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	let data = $state<Tila | null>(null);
	let failed = $state(false);
	let busy = $state(false);
	let ajastin: ReturnType<typeof setTimeout> | null = null;

	async function load(): Promise<void> {
		try {
			data = await get<Tila>('/api/admin/matka');
			failed = false;
		} catch {
			failed = true;
		}
		if (ajastin) clearTimeout(ajastin);
		const kesken = data?.versiot?.some((v) => v.tila === 'jonossa' || v.tila === 'tekeilla');
		if (kesken) ajastin = setTimeout(load, 5000);
	}

	onMount(() => {
		void load();
		return () => {
			if (ajastin) clearTimeout(ajastin);
		};
	});

	async function poista(avain: string): Promise<void> {
		busy = true;
		try {
			await del(`/api/admin/matka/${avain}`);
			onnotice(t.matkaAdmin.poistettu);
			await load();
		} catch {
			onnotice(t.app.offline);
		} finally {
			busy = false;
		}
	}

	const when = (iso: string | null) => (iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '');
</script>

{#if data?.kaytossa}
	<section aria-labelledby="matka-otsikko" data-matka-admin>
		<h2 id="matka-otsikko">{t.matkaAdmin.otsikko}</h2>
		<p class="muted small">{t.matkaAdmin.ohje}</p>
		<p class="small" data-matka-kaytto>{t.matkaAdmin.kaytto(data.kaytetty ?? 0, data.raja ?? 0, data.paivat ?? 0)}</p>
		{#if !data.tekijaElossa}
			<p class="notice error" data-matka-tekija-alhaalla>{t.matkaAdmin.tekijaAlhaalla}</p>
		{/if}
		{#if failed}
			<p class="notice error">{t.app.offline}</p>
		{:else if data.versiot?.length}
			<ul>
				{#each data.versiot as v (v.avain)}
					<li data-matka-rivi={v.tila}>
						<div class="rivi">
							<span class="nimi">{v.nimi}</span>
							<button class="btn quiet" type="button" data-matka-poista disabled={busy} onclick={() => poista(v.avain)}>{t.matkaAdmin.poista}</button>
						</div>
						<span class="muted small">
							{t.matkaAdmin.tila[v.tila] ?? v.tila}{#if v.tila === 'tekeilla'}{' '}{Math.round(v.edistys * 100)} %{/if}
							· {t.matkaAdmin.tapa[v.tapa] ?? v.tapa}{#if v.koko}{' '}· {t.matkaAdmin.koko(v.koko)}{/if}
							· {when(v.kaytetty ?? v.luotu)}{#if v.pyytaja}{' '}· {v.pyytaja}{/if}{#if v.syy}{' '}· {v.syy}{/if}
						</span>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="muted small">{t.matkaAdmin.eiVersioita}</p>
		{/if}
	</section>
{:else if failed}
	<p class="notice error">{t.app.offline}</p>
{/if}

<style>
	section {
		display: grid;
		gap: 1rem;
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
		display: grid;
		gap: 0.15rem;
	}
	.rivi {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.6rem;
	}
	.nimi {
		overflow-wrap: anywhere;
	}
	.small {
		font-size: var(--fs-s);
	}
</style>
