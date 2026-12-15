<script lang="ts">
	// 0.39.0: kielimalli ylläpidossa (Tekoäly-sivun toinen osa). Osoite, malli ja avain (salattuna), paikallinen vai
	// pilvi (pilvelle varoitus ja erillinen vahvistus), kyvyt, lapsiprofiilit, kokeilu ja poisto kokonaan.
	import { onMount } from 'svelte';
	import { ApiError, del, get, post, put } from '$lib/api';
	import { ts } from '$lib/i18n/setup';
	import { kielimalliVirhe } from '$lib/kielimalli';
	import { session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';

	type Tila = {
		configured: boolean;
		enabled: boolean;
		locked: boolean;
		url: string;
		model: string;
		hasKey: boolean;
		cloud: boolean;
		host: string;
		cloudConfirmed: boolean;
		info: boolean;
		tips: boolean;
		children: boolean;
		profilesConsented: number;
	};

	const k = $derived(ts.llm);

	let tila = $state<Tila | null>(null);
	let url = $state('');
	let malli = $state('');
	let avain = $state('');
	let poistaAvain = $state(false);
	let vahvista = $state(false);
	let lisatieto = $state(true);
	let vinkit = $state(true);
	let lapset = $state(false);
	let virhe = $state('');
	let ilmoitus = $state('');
	let testi = $state<{ ok: boolean; text: string } | null>(null);
	let kesken = $state(false);

	/** Pilveä vai omaa verkkoa: sama sääntö kuin palvelimella (palvelimen luokitus ratkaisee tallennettaessa). */
	function onPilvi(u: string): boolean {
		let h: string;
		try {
			h = new URL(u).hostname.replace(/^\[|\]$/g, '').toLowerCase();
		} catch {
			return false;
		}
		if (h === 'localhost' || !h.includes('.') || /\.(local|lan|home\.arpa|internal|localhost)$/.test(h)) return false;
		const m = h.match(/^(\d+)\.(\d+)\.\d+\.\d+$/);
		if (m) {
			const [a, b] = [Number(m[1]), Number(m[2])];
			return !(a === 10 || a === 127 || (a === 172 && b >= 16 && b < 32) || (a === 192 && b === 168) || (a === 169 && b === 254) || (a === 100 && b >= 64 && b < 128));
		}
		if (h.includes(':')) return !(h === '::1' || /^f[cd]/.test(h) || /^fe[89ab]/.test(h));
		return true;
	}
	const isanta = (u: string): string => {
		try {
			return new URL(u).hostname;
		} catch {
			return '';
		}
	};

	const pilvi = $derived(url.trim() !== '' && onPilvi(url.trim()));
	const vahvistettu = $derived(!!tila?.cloudConfirmed && isanta(url.trim()) === tila?.host);

	function tayta(t: Tila): void {
		tila = t;
		url = t.url;
		malli = t.model;
		lisatieto = t.info;
		vinkit = t.tips;
		lapset = t.children;
		vahvista = t.cloudConfirmed;
		avain = '';
		poistaAvain = false;
	}

	async function lataa(): Promise<void> {
		try {
			tayta(await get<Tila>('/api/admin/kielimalli'));
		} catch {
			virhe = k.loadFailed;
		}
	}

	const viesti = (e: unknown): string =>
		e instanceof ApiError && typeof e.data?.message === 'string' ? `${k.saveFailed}: ${e.data.message}` : k.saveFailed;

	async function tallenna(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		kesken = true;
		virhe = ilmoitus = '';
		testi = null;
		const runko: Record<string, unknown> = { info: lisatieto, tips: vinkit, children: lapset };
		if (!tila?.locked) {
			runko.url = url.trim();
			runko.model = malli.trim();
			if (avain.trim()) runko.key = avain.trim();
			else if (poistaAvain) runko.key = '';
		}
		if (pilvi || tila?.cloud) runko.confirmCloud = pilvi && vahvista;
		try {
			tayta(await put<Tila>('/api/admin/kielimalli', runko));
			ilmoitus = k.saved;
			session.set(await get<Me>('/api/me'));
		} catch (e) {
			virhe = viesti(e);
		} finally {
			kesken = false;
		}
	}

	async function kokeile(): Promise<void> {
		kesken = true;
		testi = null;
		try {
			const r = await post<{ ok: boolean; ms?: number; error?: string }>('/api/admin/kielimalli/testi', {});
			testi = r.ok ? { ok: true, text: k.testOk(r.ms ?? 0) } : { ok: false, text: `${k.testFail} ${kielimalliVirhe(r.error ?? '')}` };
		} catch (e) {
			testi = { ok: false, text: viesti(e) };
		} finally {
			kesken = false;
		}
	}

	async function poista(): Promise<void> {
		kesken = true;
		virhe = ilmoitus = '';
		try {
			await del('/api/admin/kielimalli');
			await lataa();
			ilmoitus = k.removed;
			session.set(await get<Me>('/api/me'));
		} catch (e) {
			virhe = viesti(e);
		} finally {
			kesken = false;
		}
	}

	onMount(lataa);
</script>

<section aria-labelledby="llm-otsikko" class="kielimalli" data-testid="kielimalli-admin">
	<h2 id="llm-otsikko">{k.title}</h2>
	<p class="muted">{k.lead}</p>
	{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}
	{#if ilmoitus}<p class="muted small" role="status" data-llm-ilmoitus>{ilmoitus}</p>{/if}

	{#if tila}
		{#if !tila.configured}<p data-llm-tila="ei"><strong>{k.notConfigured}</strong></p>{/if}
		<form onsubmit={tallenna}>
			<label class="kentta">
				<span>{k.url}</span>
				<input class="input" type="url" bind:value={url} disabled={tila.locked} placeholder="http://ollama:11434" required data-llm-url />
				<small class="muted">{tila.locked ? k.locked : k.urlHint}</small>
			</label>
			{#if url.trim()}
				<p class="merkki" class:pilvi data-llm-luokka={pilvi ? 'pilvi' : 'oma'}>{pilvi ? k.cloudBadge : k.localBadge}</p>
			{/if}
			{#if pilvi}
				<div class="varoitus" role="alert" data-llm-pilvivaroitus>
					<p>{k.cloudWarn(isanta(url.trim()))}</p>
					<label class="valinta">
						<input type="checkbox" bind:checked={vahvista} data-llm-vahvista />
						<span>{k.confirmCloud}</span>
					</label>
					{#if vahvistettu && tila.profilesConsented >= 0}<p class="muted small">{k.consented(tila.profilesConsented)}</p>{/if}
				</div>
			{/if}
			<label class="kentta">
				<span>{k.model}</span>
				<input class="input" type="text" bind:value={malli} disabled={tila.locked} maxlength="120" data-llm-malli />
				<small class="muted">{k.modelHint}</small>
			</label>
			{#if !tila.locked}
				<label class="kentta">
					<span>{k.key}</span>
					<input class="input" type="password" bind:value={avain} autocomplete="off" maxlength="400" data-llm-avain />
					<small class="muted">{k.keyHint}{#if tila.hasKey} {k.keySaved}{/if}</small>
				</label>
				{#if tila.hasKey}
					<label class="valinta"><input type="checkbox" bind:checked={poistaAvain} /> <span>{k.keyRemove}</span></label>
				{/if}
			{/if}

			<fieldset>
				<legend>{k.capabilities}</legend>
				<label class="valinta"><input type="checkbox" bind:checked={lisatieto} data-llm-lisatieto /> <span>{k.info}</span></label>
				<label class="valinta"><input type="checkbox" bind:checked={vinkit} data-llm-vinkit /> <span>{k.tips}</span></label>
				<label class="valinta"><input type="checkbox" bind:checked={lapset} data-llm-lapset /> <span>{k.children}</span></label>
				<p class="muted small">{k.childrenHint}</p>
			</fieldset>

			<div class="napit">
				<button class="btn primary" type="submit" disabled={kesken || (pilvi && !vahvista)} data-llm-tallenna>{k.save}</button>
				<button class="btn" type="button" disabled={kesken || !tila.configured} onclick={kokeile} data-llm-kokeile>{k.test}</button>
			</div>
			{#if testi}<p class:ok={testi.ok} class:virhe={!testi.ok} role="status" data-llm-testi={testi.ok ? 'ok' : 'virhe'}>{testi.text}</p>{/if}
		</form>

		{#if tila.configured && !tila.locked}
			<h3>{k.removeTitle}</h3>
			<p class="muted small">{k.removeWhat}</p>
			<p><button class="btn danger" type="button" disabled={kesken} onclick={poista} data-llm-poista>{k.remove}</button></p>
		{/if}
	{/if}
</section>

<style>
	.kielimalli {
		display: grid;
		gap: 0.8rem;
		min-width: 0;
		margin-top: 1.6rem;
		padding-top: 1.2rem;
		border-top: 1px solid color-mix(in srgb, currentColor 15%, transparent);
	}

	form {
		display: grid;
		gap: 0.8rem;
		min-width: 0;
	}

	.kentta {
		display: grid;
		gap: 0.3rem;
		min-width: 0;
	}

	.kentta input {
		min-width: 0;
		width: 100%;
	}

	fieldset {
		display: grid;
		gap: 0.5rem;
		min-width: 0;
		border: 1px solid color-mix(in srgb, currentColor 15%, transparent);
		border-radius: 12px;
		padding: 0.7rem 1rem;
	}

	.valinta {
		display: flex;
		align-items: flex-start;
		gap: 0.6rem;
		cursor: pointer;
	}

	.merkki {
		margin: 0;
		color: var(--lichen);
		font-size: 0.9rem;
	}

	.merkki.pilvi {
		color: var(--lingon);
		font-weight: 600;
	}

	.varoitus {
		padding: 0.8rem 1rem;
		border: 1px solid var(--lingon);
		border-radius: 12px;
		display: grid;
		gap: 0.6rem;
		overflow-wrap: anywhere;
	}

	.varoitus p {
		margin: 0;
	}

	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.ok {
		color: var(--lichen);
	}

	.virhe {
		color: var(--lingon);
	}

	h3 {
		font-size: var(--fs-l);
	}
</style>
