<script lang="ts">
	import { ApiError, del, get, put } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { KuvaAlbumi, KuvatTila } from '$lib/types';

	// 1.10 (päätös 6.12.2026: B): Asetukset → Perhe → Kuvat (Immich). Pääprofiili liittää oman Immich-avaimensa
	// (vain lukuoikeudet) ja valitsee, mitkä albumit tilin muut profiilit näkevät. Avain ei palaa selaimelle.
	let { guarded, onnotice }: { guarded: (fn: () => Promise<unknown>) => Promise<string | null>; onnotice: (text: string) => void } = $props();

	type Prof = { id: string; nimi: string; tyyppi: string; albumit: { id: string; nimi: string }[] };

	let tila = $state<KuvatTila | null>(null);
	let avain = $state('');
	let virhe = $state('');
	let busy = $state(false);
	let vahvista = $state(false);
	let profiilit = $state<Prof[] | null>(null);
	let albumit = $state<KuvaAlbumi[]>([]);
	let valinnat = $state<Record<string, string[]>>({});
	let tallennettu = $state<Record<string, string[]>>({});

	async function lataa(): Promise<void> {
		try {
			tila = await get<KuvatTila>('/api/kuvat');
			if (tila.avain && tila.omistaja) lataaProfiilit();
		} catch {
			tila = null;
		}
	}

	async function lataaProfiilit(): Promise<void> {
		try {
			const r = await get<{ profiilit: Prof[]; albumit: KuvaAlbumi[] }>('/api/kuvat/profiilit');
			profiilit = r.profiilit;
			albumit = r.albumit;
			valinnat = Object.fromEntries(r.profiilit.map((p) => [p.id, p.albumit.map((a) => a.id)]));
			tallennettu = Object.fromEntries(r.profiilit.map((p) => [p.id, p.albumit.map((a) => a.id)]));
		} catch {
			profiilit = [];
		}
	}

	$effect(() => {
		if (session.me?.profile?.id) lataa();
	});

	function selitys(e: unknown): string {
		if (!(e instanceof ApiError)) return t.app.offline;
		const m = typeof e.data?.message === 'string' ? e.data.message : '';
		const v = t.kuvat.asetukset.virheet;
		if (m === 'kuvat:muoto') return v.muoto;
		if (m === 'kuvat:hylatty') return v.hylatty;
		if (m === 'kuvat:kaikki') return v.kaikki;
		if (m.startsWith('kuvat:kirjoitus:')) return v.kirjoitus(m.slice('kuvat:kirjoitus:'.length).replaceAll(',', ', '));
		if (m.startsWith('kuvat:puuttuu:')) return v.puuttuu(m.slice('kuvat:puuttuu:'.length).replaceAll(',', ', '));
		return m || v.muu;
	}

	/** `guarded` kysyy pääprofiilin PIN-koodin tarvittaessa; muut virheet heitetään eteenpäin selitettäviksi. */
	async function suojattu(fn: () => Promise<unknown>): Promise<boolean> {
		let kiinni: unknown = null;
		const pin = await guarded(async () => {
			try {
				await fn();
			} catch (e) {
				if (e instanceof ApiError && e.code === 'pin_required') throw e;
				kiinni = e;
			}
		});
		if (pin) {
			virhe = pin;
			return false;
		}
		if (kiinni) {
			virhe = selitys(kiinni);
			return false;
		}
		return true;
	}

	async function liita(e: Event): Promise<void> {
		e.preventDefault();
		if (!avain.trim() || busy) return;
		busy = true;
		virhe = '';
		const ok = await suojattu(async () => {
			tila = await put<KuvatTila>('/api/kuvat/avain', { avain: avain.trim() });
		});
		busy = false;
		if (ok) {
			avain = '';
			onnotice(t.kuvat.asetukset.tallennettu);
			await session.refresh();
			lataaProfiilit();
		}
	}

	async function poista(): Promise<void> {
		if (!vahvista) {
			vahvista = true;
			return;
		}
		busy = true;
		virhe = '';
		const ok = await suojattu(async () => {
			tila = await del<KuvatTila>('/api/kuvat/avain');
		});
		busy = false;
		vahvista = false;
		if (ok) {
			profiilit = null;
			onnotice(t.kuvat.asetukset.poistettu);
			await session.refresh();
		}
	}

	function vaihda(profiili: string, albumi: string): void {
		const nyt = valinnat[profiili] ?? [];
		valinnat[profiili] = nyt.includes(albumi) ? nyt.filter((a) => a !== albumi) : [...nyt, albumi];
	}

	const muuttunut = (id: string) => JSON.stringify([...(valinnat[id] ?? [])].sort()) !== JSON.stringify([...(tallennettu[id] ?? [])].sort());

	async function tallennaProfiili(p: Prof): Promise<void> {
		busy = true;
		virhe = '';
		const ok = await suojattu(async () => {
			const r = await put<{ albumit: { id: string }[] }>(`/api/kuvat/profiilit/${p.id}`, { albumit: valinnat[p.id] ?? [] });
			tallennettu[p.id] = r.albumit.map((a) => a.id);
			valinnat[p.id] = r.albumit.map((a) => a.id);
		});
		busy = false;
		if (ok) onnotice(t.kuvat.asetukset.albumitTallennettu(p.nimi));
	}
</script>

{#if tila?.kaytossa}
	<section aria-labelledby="kuvat-asetukset" data-kuvat-asetukset>
		<h2 id="kuvat-asetukset">{t.kuvat.asetukset.title}</h2>
		{#if !tila.omistaja}
			<p class="muted">{t.kuvat.asetukset.vainPaaprofiili}</p>
		{:else if tila.avain}
			<p data-kuvat-liitetty>{t.kuvat.asetukset.liitetty(tila.nimi ?? '')}</p>
			<div class="row">
				<button class="btn" class:danger={vahvista} type="button" disabled={busy} onclick={poista} data-kuvat-poista>
					{vahvista ? t.kuvat.asetukset.vahvistaPoisto : t.kuvat.asetukset.poista}
				</button>
				{#if vahvista}<button class="btn quiet" type="button" onclick={() => (vahvista = false)}>{t.kuvat.asetukset.peru}</button>{/if}
			</div>

			<h3>{t.kuvat.asetukset.profiilitTitle}</h3>
			<p class="muted">{t.kuvat.asetukset.profiilitHint}</p>
			{#if profiilit === null}
				<p class="muted">{t.app.loading}</p>
			{:else if !profiilit.length}
				<p class="muted">{t.kuvat.asetukset.eiProfiileja}</p>
			{:else if !albumit.length}
				<p class="muted">{t.kuvat.asetukset.eiAlbumeja}</p>
			{:else}
				{#each profiilit as p (p.id)}
					<fieldset class="profiili" data-kuvat-profiili={p.id}>
						<legend>{p.nimi}</legend>
						<div class="albumit">
							{#each albumit as a (a.id)}
								<label class="albumi">
									<input type="checkbox" checked={(valinnat[p.id] ?? []).includes(a.id)} onchange={() => vaihda(p.id, a.id)} data-kuvat-albumi={a.id} />
									<span>{a.nimi}{#if a.jaettu} <small class="muted">· {t.kuvat.jaettu}</small>{/if}</span>
								</label>
							{/each}
						</div>
						<button class="btn" type="button" disabled={busy || !muuttunut(p.id)} onclick={() => tallennaProfiili(p)} data-kuvat-tallenna={p.id}>{t.kuvat.asetukset.tallennaAlbumit}</button>
					</fieldset>
				{/each}
			{/if}
		{:else}
			<p class="muted">{t.kuvat.asetukset.intro} <a href="https://immich.app" target="_blank" rel="noopener noreferrer" data-immich-koti>immich.app ↗</a></p>
			<p>{t.kuvat.asetukset.ohje}</p>
			<ol class="ohje">
				<li>
					{t.kuvat.asetukset.ohjeet[0]}
					{#if tila.immichUrl}<a href={`${tila.immichUrl}/user-settings?isOpen=api-keys`} target="_blank" rel="noopener noreferrer">{t.kuvat.asetukset.avaaAvaimet}</a>{/if}
				</li>
				<li>{t.kuvat.asetukset.ohjeet[1]}</li>
				<li>
					{t.kuvat.asetukset.ohjeet[2]}
					<span class="oikeudet">{#each tila.oikeudet ?? [] as o (o)}<code>{o}</code>{/each}</span>
				</li>
				<li>{t.kuvat.asetukset.ohjeet[3]}</li>
			</ol>
			<form class="avain" onsubmit={liita}>
				<label>
					<span>{t.kuvat.asetukset.avainKentta}</span>
					<input class="input" type="password" bind:value={avain} autocomplete="off" spellcheck="false" maxlength="200" data-kuvat-avain />
				</label>
				<button class="btn" type="submit" disabled={busy || !avain.trim()} data-kuvat-liita>{t.kuvat.asetukset.tallenna}</button>
			</form>
		{/if}
		{#if virhe}<p class="notice error" role="alert" data-kuvat-virhe>{virhe}</p>{/if}
	</section>
{/if}

<style>
	h3 {
		margin: 1.2rem 0 0.2rem;
		font-size: var(--fs-m);
	}

	.ohje {
		display: grid;
		gap: 0.4rem;
		padding-left: 1.3rem;
		margin: 0.4rem 0 0.8rem;
	}

	.oikeudet {
		display: flex;
		flex-wrap: wrap;
		gap: 0.3rem;
		margin-top: 0.3rem;
	}

	code {
		padding: 0.05rem 0.4rem;
		border-radius: 6px;
		background: var(--night-2, #1b2230);
		font-size: var(--fs-xs);
	}

	.avain {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: 0.8rem;
	}

	.avain label {
		display: grid;
		gap: 0.3rem;
		flex: 1 1 18rem;
	}

	.profiili {
		border: 1px solid var(--line);
		border-radius: var(--radius, 12px);
		padding: 0.8rem 1rem 1rem;
		margin: 0.8rem 0 0;
		display: grid;
		gap: 0.7rem;
		justify-items: start;
	}

	legend {
		font-weight: 600;
		padding: 0 0.3rem;
	}

	.albumit {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(14rem, 1fr));
		gap: 0.4rem 1rem;
		width: 100%;
	}

	.albumi {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.danger {
		background: var(--danger, #b3261e);
		color: #fff;
	}
</style>
