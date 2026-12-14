<script lang="ts">
	// 0.35.0 (Niilan valinta B, 15.12.2026): ylläpitäjän lokinäkymä. Deplexin omat tapahtumat (muistista,
	// viimeiset 3000) ja mediamoottorin lokitiedostot Jellyfinin rajapinnasta. Salaisuudet peitetään palvelimella.
	import { onDestroy, untrack } from 'svelte';
	import { api } from '$lib/api';
	import { ts } from '$lib/i18n/setup';

	type Rivi = { n: number; aika: string; taso: string; kohde: string; viesti: string; pyynto: boolean };
	type DeplexVastaus = { lahde: 'deplex'; kapasiteetti: number; viimeisin: number; rivit: Rivi[] };
	type JfTiedosto = { nimi: string; koko: number; muokattu: string };
	type JfVastaus = { lahde: 'jellyfin'; virhe?: string; tiedostot: JfTiedosto[]; tiedosto?: string; katkaistu?: boolean; rivit: string[] };
	type Taso = 'error' | 'warn' | 'events' | 'all';

	const l = ts.loki;
	let lahde = $state<'deplex' | 'jellyfin'>('deplex');
	let taso = $state<Taso>('events');
	let haku = $state('');
	let seuraa = $state(false);
	let busy = $state(false);
	let virhe = $state<string | null>(null);

	let rivit = $state<Rivi[]>([]);
	let kapasiteetti = $state(3000);
	let viimeisin = 0;

	let jf = $state<JfVastaus | null>(null);
	let jfTiedosto = $state<string | null>(null);

	const TASOT: Record<Taso, string[]> = { error: ['ERROR'], warn: ['ERROR', 'WARN'], events: [], all: [] };
	// Jellyfinin rivit alkavat "[2026-12-15 00:01:02.123 +02:00] [ERR] …"
	const JF_TASO: Record<Taso, RegExp | null> = { error: /\[(ERR|FTL)\]/, warn: /\[(ERR|FTL|WRN)\]/, events: null, all: null };

	const hakuPieni = $derived(haku.trim().toLowerCase());
	const deplexNakyvat = $derived.by(() => {
		const sallitut = TASOT[taso];
		return rivit
			.filter((r) => (sallitut.length === 0 || sallitut.includes(r.taso)) && (taso !== 'events' || !r.pyynto) && (!hakuPieni || `${r.kohde} ${r.viesti}`.toLowerCase().includes(hakuPieni)))
			.slice()
			.reverse();
	});
	const jfNakyvat = $derived.by(() => {
		const re = JF_TASO[taso];
		// Jatkorivit (pinot) kuuluvat edelliseen riviin: suodatetaan merkinnöittäin.
		const merkinnat: string[] = [];
		for (const r of jf?.rivit ?? []) {
			if (/^\[\d{4}-\d{2}-\d{2} /.test(r) || merkinnat.length === 0) merkinnat.push(r);
			else merkinnat[merkinnat.length - 1] += '\n' + r;
		}
		return merkinnat.filter((m) => (!re || re.test(m)) && (!hakuPieni || m.toLowerCase().includes(hakuPieni))).reverse();
	});
	const kaikkiaan = $derived(lahde === 'deplex' ? rivit.length : (jf?.rivit.length ?? 0));
	const naytetaan = $derived(lahde === 'deplex' ? deplexNakyvat.length : jfNakyvat.length);

	async function lataaDeplex(vainUudet = false) {
		const d = await api<DeplexVastaus>('GET', `/api/admin/loki?lahde=deplex${vainUudet ? `&jalkeen=${viimeisin}` : ''}`);
		kapasiteetti = d.kapasiteetti;
		if (vainUudet) {
			if (d.rivit.length) rivit = [...rivit, ...d.rivit].slice(-d.kapasiteetti);
		} else {
			rivit = d.rivit;
		}
		viimeisin = d.viimeisin;
	}

	async function lataaJellyfin() {
		const q = jfTiedosto ? `&tiedosto=${encodeURIComponent(jfTiedosto)}` : '';
		jf = await api<JfVastaus>('GET', `/api/admin/loki?lahde=jellyfin${q}`);
		jfTiedosto = jf.tiedosto ?? null;
	}

	async function lataa() {
		busy = true;
		virhe = null;
		try {
			if (lahde === 'deplex') await lataaDeplex();
			else await lataaJellyfin();
		} catch {
			virhe = l.failed;
		} finally {
			busy = false;
		}
	}

	let ajastin: ReturnType<typeof setInterval> | null = null;
	$effect(() => {
		if (ajastin) clearInterval(ajastin);
		ajastin = null;
		if (seuraa && lahde === 'deplex') {
			ajastin = setInterval(() => {
				lataaDeplex(true).catch(() => {});
			}, 3000);
		}
	});
	onDestroy(() => {
		if (ajastin) clearInterval(ajastin);
	});

	// Ensimmäinen lataus ja lähteen vaihto. untrack: lataa() lukee ja kirjoittaa tilaa (vrt. 0.34.3:n silmukka).
	$effect(() => {
		void lahde;
		untrack(() => lataa());
	});

	function vaihdaTiedosto(e: Event) {
		jfTiedosto = (e.currentTarget as HTMLSelectElement).value;
		lataa();
	}

	const aikaa = (iso: string) => {
		const d = new Date(iso);
		return Number.isNaN(d.getTime()) ? iso : d.toLocaleString(undefined, { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit' });
	};
	const koko = (b: number) => (b > 1024 * 1024 ? `${(b / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} kB`);

	function lataaTiedostona() {
		const teksti =
			lahde === 'deplex'
				? deplexNakyvat
						.slice()
						.reverse()
						.map((r) => `${r.aika} ${r.taso.padEnd(5)} ${r.kohde}: ${r.viesti}`)
						.join('\n')
				: jfNakyvat.slice().reverse().join('\n');
		const nyt = new Date();
		const p = (x: number) => String(x).padStart(2, '0');
		const nimi = `${lahde}-loki-${nyt.getFullYear()}${p(nyt.getMonth() + 1)}${p(nyt.getDate())}-${p(nyt.getHours())}${p(nyt.getMinutes())}.txt`;
		const url = URL.createObjectURL(new Blob([teksti + '\n'], { type: 'text/plain;charset=utf-8' }));
		const a = document.createElement('a');
		a.href = url;
		a.download = nimi;
		a.click();
		setTimeout(() => URL.revokeObjectURL(url), 1000);
	}
</script>

<section aria-labelledby="loki-otsikko" class="loki" data-testid="loki">
	<h2 id="loki-otsikko">{l.title}</h2>
	<p class="muted">{l.lead}</p>

	<div class="lahteet" role="radiogroup" aria-label={l.title}>
		{#each ['deplex', 'jellyfin'] as const as x (x)}
			<button type="button" class="btn" class:valittu={lahde === x} role="radio" aria-checked={lahde === x} onclick={() => (lahde = x)} data-testid={`loki-lahde-${x}`}>
				{l.sources[x]}
			</button>
		{/each}
	</div>

	<div class="saatimet">
		<label class="field">
			<span>{l.level}</span>
			<select class="input" bind:value={taso} data-testid="loki-taso">
				{#each ['events', 'error', 'warn', 'all'] as const as x (x)}<option value={x}>{l.levels[x]}</option>{/each}
			</select>
		</label>
		<label class="field haku">
			<span>{l.search}</span>
			<input class="input" type="search" bind:value={haku} data-testid="loki-haku" />
		</label>
		{#if lahde === 'jellyfin' && jf?.tiedostot.length}
			<label class="field tiedosto">
				<span>{l.file}</span>
				<select class="input" value={jfTiedosto ?? ''} onchange={vaihdaTiedosto} data-testid="loki-tiedosto">
					{#each jf.tiedostot as f (f.nimi)}<option value={f.nimi}>{f.nimi} ({koko(f.koko)})</option>{/each}
				</select>
			</label>
		{/if}
		{#if lahde === 'deplex'}
			<label class="seuraa"><input type="checkbox" bind:checked={seuraa} data-testid="loki-seuraa" /> {l.follow}</label>
		{/if}
		<button class="btn" type="button" onclick={lataa} disabled={busy} data-testid="loki-paivita">{l.refresh}</button>
		<button class="btn" type="button" onclick={lataaTiedostona} disabled={naytetaan === 0} data-testid="loki-lataa">{l.download}</button>
	</div>

	{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}
	{#if lahde === 'jellyfin' && jf?.virhe}<p class="virhe" role="alert">{l.unreachable}</p>{/if}

	<p class="muted small">
		<span data-testid="loki-maara">{l.count(naytetaan, kaikkiaan)}</span> · {l.newestFirst}
		{#if lahde === 'deplex'} · {l.memoryNote(kapasiteetti)}{/if}
		{#if lahde === 'jellyfin' && jf?.katkaistu} · {l.truncated(jf.rivit.length)}{/if}
	</p>

	<div class="rivit" data-testid="loki-rivit" tabindex="-1">
		{#if naytetaan === 0 && !busy}
			<p class="muted">{l.empty}</p>
		{:else if lahde === 'deplex'}
			{#each deplexNakyvat as r (r.n)}
				<div class="rivi" data-taso={r.taso}>
					<span class="aika">{aikaa(r.aika)}</span>
					<span class="taso">{r.taso}</span>
					<span class="kohde">{r.kohde}</span>
					<span class="viesti">{r.viesti}</span>
				</div>
			{/each}
		{:else}
			{#each jfNakyvat as m, i (i)}
				<div class="rivi jf" data-taso={/\[(ERR|FTL)\]/.test(m) ? 'ERROR' : /\[WRN\]/.test(m) ? 'WARN' : 'INFO'}>
					<span class="viesti">{m}</span>
				</div>
			{/each}
		{/if}
	</div>
</section>

<style>
	.loki {
		min-width: 0;
		max-width: 100%;
	}
	.saatimet .tiedosto {
		flex: 1 1 14rem;
	}
	.tiedosto select {
		width: 100%;
	}
	.lahteet {
		display: flex;
		gap: 0.5rem;
		margin: 0.6rem 0;
	}
	.lahteet .valittu {
		outline: 2px solid var(--accent, #e0bc68);
	}
	.saatimet {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem 1rem;
		align-items: end;
		margin-bottom: 0.6rem;
	}
	.saatimet label {
		min-width: 0;
		max-width: 100%;
	}
	.saatimet select {
		max-width: 100%;
	}
	.saatimet label.seuraa {
		display: flex;
		align-items: center;
		gap: 0.4rem;
	}
	.haku input {
		width: 16rem;
		max-width: 100%;
	}
	.small {
		font-size: 0.85rem;
	}
	.virhe {
		color: var(--danger, #e66);
	}
	.rivit {
		max-height: 65vh;
		overflow: auto;
		font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
		font-size: 0.8rem;
		line-height: 1.35;
		border-radius: 8px;
		background: color-mix(in srgb, currentColor 5%, transparent);
		padding: 0.4rem 0.6rem;
	}
	.rivi {
		display: grid;
		grid-template-columns: auto auto auto 1fr;
		gap: 0 0.7rem;
		padding: 0.15rem 0;
		border-bottom: 1px solid color-mix(in srgb, currentColor 8%, transparent);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.rivi.jf {
		grid-template-columns: 1fr;
	}
	.aika,
	.kohde {
		opacity: 0.65;
		white-space: nowrap;
	}
	.taso {
		font-weight: 600;
	}
	.rivi[data-taso='ERROR'] .taso,
	.rivi.jf[data-taso='ERROR'] .viesti {
		color: var(--danger, #e66);
	}
	.rivi[data-taso='WARN'] .taso,
	.rivi.jf[data-taso='WARN'] .viesti {
		color: var(--warn, #e0a030);
	}
	@media (max-width: 700px) {
		.rivi {
			grid-template-columns: auto 1fr;
		}
		.kohde {
			display: none;
		}
		.viesti {
			grid-column: 1 / -1;
		}
	}
</style>
