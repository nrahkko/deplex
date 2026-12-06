<script lang="ts">
	import { ApiError, del, get, put } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { UutuusAsetukset, UutuusVastaus } from '$lib/types';

	// 1.3 (päätös 3.12.2026, suunnitelma 4.3): Asetukset → Ilmoitukset. Profiilin valinnat koskevat puhelimen
	// ilmoituksia ja etusivun Uutta sinulle -riviä. Puhelin tilataan puhelinsovelluksesta; täällä voi poistaa.
	let { onnotice }: { onnotice: (text: string) => void } = $props();

	const JAKSOT = ['seuratut', 'kaikki', 'ei'] as const;
	const TUNNIT = Array.from({ length: 24 }, (_, i) => i);

	let data = $state<UutuusVastaus | null>(null);
	let busy = $state(false);
	let error = $state('');

	const profileId = $derived(session.me?.profile?.id);
	const a = $derived(data?.asetukset);
	const hiljainen = $derived(!!a && a.hiljaaAlku !== a.hiljaaLoppu);

	async function load(): Promise<void> {
		error = '';
		try {
			data = await get<UutuusVastaus>('/api/me/uutuudet');
		} catch {
			error = t.app.offline;
		}
	}

	$effect(() => {
		if (profileId) load();
	});

	async function tallenna(muutos: Partial<UutuusAsetukset>): Promise<void> {
		if (!a) return;
		busy = true;
		error = '';
		try {
			data = await put<UutuusVastaus>('/api/me/uutuudet', { ...a, ...muutos });
			onnotice(t.uutuudet.tallennettu);
		} catch (e) {
			error = e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : t.uutuudet.virhe;
		} finally {
			busy = false;
		}
	}

	async function poista(id: string): Promise<void> {
		busy = true;
		error = '';
		try {
			data = await del<UutuusVastaus>(`/api/me/uutuudet/laitteet/${id}`);
		} catch {
			error = t.uutuudet.virhe;
			await load();
		} finally {
			busy = false;
		}
	}

	const tunti = (h: number) => `${String(h).padStart(2, '0')}.00`;

	function aika(iso: string): string {
		const d = new Date(iso);
		const tanaan = new Date().toDateString() === d.toDateString();
		return tanaan
			? d.toLocaleTimeString(dateLocale, { hour: '2-digit', minute: '2-digit' })
			: d.toLocaleString(dateLocale, { day: 'numeric', month: 'numeric', hour: '2-digit', minute: '2-digit' });
	}
</script>

<section aria-label={t.asetukset.osiot.ilmoitukset} data-uutuusasetukset>
	<p class="muted">{t.uutuudet.intro}</p>
	{#if error}<p class="notice error" role="alert">{error}</p>{/if}
	{#if !data || !a}
		{#if !error}<p class="muted">{t.app.loading}</p>{/if}
	{:else}
		<fieldset>
			<legend>{t.uutuudet.mista}</legend>
			<label class="check">
				<input type="checkbox" checked={a.elokuvat} disabled={busy} data-uutuus-elokuvat
					onchange={(e) => tallenna({ elokuvat: (e.currentTarget as HTMLInputElement).checked })} />
				<span>{t.uutuudet.elokuvat}</span>
			</label>
			<label class="check">
				<input type="checkbox" checked={a.sarjat} disabled={busy} data-uutuus-sarjat
					onchange={(e) => tallenna({ sarjat: (e.currentTarget as HTMLInputElement).checked })} />
				<span>{t.uutuudet.sarjat}</span>
			</label>
			<p class="label">{t.uutuudet.jaksot}</p>
			<div class="chips" role="radiogroup" aria-label={t.uutuudet.jaksot} data-uutuus-jaksot>
				{#each JAKSOT as j (j)}
					<button type="button" role="radio" class="chip" aria-checked={a.jaksot === j} disabled={busy}
						onclick={() => tallenna({ jaksot: j })} data-arvo={j}>{t.uutuudet.jaksotValinnat[j]}</button>
				{/each}
			</div>
			<p class="muted small">{t.uutuudet.jaksotVihje}</p>
			{#if data.valikoima.musiikki}
				<label class="check">
					<input type="checkbox" checked={a.musiikki} disabled={busy} data-uutuus-musiikki
						onchange={(e) => tallenna({ musiikki: (e.currentTarget as HTMLInputElement).checked })} />
					<span>{t.uutuudet.musiikki}</span>
				</label>
			{/if}
			{#if data.valikoima.pelit}
				<label class="check">
					<input type="checkbox" checked={a.pelit} disabled={busy} data-uutuus-pelit
						onchange={(e) => tallenna({ pelit: (e.currentTarget as HTMLInputElement).checked })} />
					<span>{t.uutuudet.pelit}</span>
				</label>
			{/if}
			<p class="muted small">{t.uutuudet.lajitVihje}</p>
		</fieldset>

		<fieldset data-uutuus-hiljainen>
			<legend>{t.uutuudet.hiljainen}</legend>
			<label class="check">
				<input type="checkbox" checked={hiljainen} disabled={busy} data-hiljainen-kaytossa
					onchange={(e) =>
						tallenna((e.currentTarget as HTMLInputElement).checked ? { hiljaaAlku: 22, hiljaaLoppu: 8 } : { hiljaaAlku: 0, hiljaaLoppu: 0 })} />
				<span>{t.uutuudet.hiljainenKaytossa}</span>
			</label>
			{#if hiljainen}
				<div class="tunnit">
					<label class="field">
						<span>{t.uutuudet.alkaa}</span>
						<select class="input" disabled={busy} value={a.hiljaaAlku} data-hiljaa-alku
							onchange={(e) => tallenna({ hiljaaAlku: Number((e.currentTarget as HTMLSelectElement).value) })}>
							{#each TUNNIT.filter((h) => h !== a.hiljaaLoppu) as h (h)}<option value={h}>{tunti(h)}</option>{/each}
						</select>
					</label>
					<label class="field">
						<span>{t.uutuudet.paattyy}</span>
						<select class="input" disabled={busy} value={a.hiljaaLoppu} data-hiljaa-loppu
							onchange={(e) => tallenna({ hiljaaLoppu: Number((e.currentTarget as HTMLSelectElement).value) })}>
							{#each TUNNIT.filter((h) => h !== a.hiljaaAlku) as h (h)}<option value={h}>{tunti(h)}</option>{/each}
						</select>
					</label>
				</div>
			{/if}
			<p class="muted small">{t.uutuudet.hiljainenVihje}</p>
		</fieldset>

		<fieldset data-uutuus-puhelimet>
			<legend>{t.uutuudet.puhelimet}</legend>
			{#if data.laitteet.length}
				<ul class="laitteet">
					{#each data.laitteet as l (l.id)}
						<li data-uutuus-laite={l.id}>
							<span><strong>{l.nimi}</strong><br /><span class="muted small">{l.tarkistettu ? t.uutuudet.tarkistettu(aika(l.tarkistettu)) : t.uutuudet.eiTarkistettu}</span></span>
							<button type="button" class="btn quiet" disabled={busy} aria-label={t.uutuudet.poistaNimi(l.nimi)} onclick={() => poista(l.id)}
								data-uutuus-poista>{t.uutuudet.poista}</button>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="muted" data-uutuus-ei-puhelimia>{t.uutuudet.puhelimetTyhja}</p>
			{/if}
			<p class="muted small">{t.uutuudet.puhelimetVihje(Math.round(data.tarkistus / 3600))}</p>
		</fieldset>
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 0.6rem;
	}

	fieldset {
		border: 0;
		padding: 0;
		margin: 1.4rem 0 0;
		display: grid;
		gap: 0.7rem;
	}

	legend {
		font-weight: 600;
		margin-bottom: 0.6rem;
	}

	.label {
		margin: 0.3rem 0 0;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.small {
		font-size: var(--fs-s);
	}

	.check {
		display: flex;
		gap: 0.6rem;
		align-items: center;
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}

	.chip {
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0.45rem 0.95rem;
		background: transparent;
		color: inherit;
		cursor: pointer;
		font: inherit;
	}

	.chip[aria-checked='true'] {
		background: var(--sun);
		border-color: var(--sun);
		color: var(--sun-ink);
	}

	.chip:disabled {
		opacity: 0.5;
		cursor: default;
	}

	.tunnit {
		display: flex;
		flex-wrap: wrap;
		gap: 1rem;
	}

	.field {
		display: grid;
		gap: 0.35rem;
		min-width: 8rem;
	}

	.laitteet {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.6rem;
	}

	.laitteet li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		padding: 0.7rem 0.9rem;
		border: 1px solid var(--line);
		border-radius: var(--radius);
	}
</style>
