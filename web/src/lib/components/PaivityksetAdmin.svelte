<script lang="ts">
	// 0.18.0 (Niilan valinta C, 6.12.2026): päivitysten tarkistus ylläpidossa. Deplex ei päivitä itseään: painike hakee
	// julkaisutiedot (vain painettaessa) ja näyttää nykyisen ja uusimman version, päivityksen tyypin ja koon,
	// välissä olevien versioiden vaikutukset, linkit ja valmiin komennon asennustavan mukaan.
	import { api } from '$lib/api';
	import { ts } from '$lib/i18n/setup';
	import { locale } from '$lib/i18n';

	type Teksti = Record<string, string>;
	type Vaikutus = { kind: string; level: 'warning' | 'notice'; en: string; fi: string; version: string };
	type Julkaisu = { version: string; date?: string; summary?: Teksti; warnings?: Vaikutus[] };
	type Komento = { method: 'sh' | 'ps1' | 'compose'; command: string };
	type Tulos = {
		enabled: boolean;
		current: string;
		error?: string;
		latest?: string;
		upToDate?: boolean;
		type?: 'fix' | 'feature' | 'major' | null;
		size?: 'small' | 'large' | null;
		coversCurrent?: boolean;
		releases?: Julkaisu[];
		warnings?: Vaikutus[];
		notesUrl?: string;
		changelogUrl?: string;
		backupUrl?: string;
		installMethod?: string | null;
		commands?: Komento[];
	};

	const u = ts.upd;
	let tulos = $state<Tulos | null>(null);
	let busy = $state(false);
	let virhe = $state<string | null>(null);
	let kopioitu = $state<string | null>(null);
	const kieli = (x?: Teksti) => (x ? (locale === 'fi' || locale === 'se' ? x.fi : x.en) || x.en || '' : '');

	async function tarkista(uudelleen = false) {
		busy = true;
		virhe = null;
		try {
			tulos = await api<Tulos>('GET', `/api/admin/paivitykset${uudelleen ? '?uudelleen=1' : ''}`);
		} catch {
			virhe = u.failed;
		} finally {
			busy = false;
		}
	}

	async function kopioi(k: Komento) {
		try {
			await navigator.clipboard.writeText(k.command);
			kopioitu = k.method;
			setTimeout(() => (kopioitu = null), 2000);
		} catch {
			kopioitu = null;
		}
	}

	const varoitukset = $derived((tulos?.warnings ?? []).filter((w) => w.level === 'warning'));
	const huomiot = $derived((tulos?.warnings ?? []).filter((w) => w.level !== 'warning'));
	const shAsennus = $derived(tulos?.installMethod === 'sh' || tulos?.installMethod === 'ps1');
</script>

<section aria-labelledby="paivitykset" class="paivitykset">
	<h2 id="paivitykset">{u.title}</h2>
	<p class="muted">{u.lead}</p>

	{#if !tulos || tulos.error}
		<button class="btn" type="button" onclick={() => tarkista(!!tulos)} disabled={busy} data-testid="paivitys-tarkista">
			{busy ? u.checking : u.check}
		</button>
		<p class="muted small">{u.privacy}</p>
		{#if tulos?.error}<p class="virhe" role="alert">{u.errors[tulos.error] ?? u.failed}</p>{/if}
		{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}
	{:else if !tulos.enabled}
		<p class="muted">{u.off}</p>
	{:else}
		<dl class="facts">
			<div><dt>{u.current}</dt><dd data-testid="paivitys-nykyinen">{tulos.current}</dd></div>
			<div><dt>{u.latest}</dt><dd data-testid="paivitys-uusin">{tulos.latest}</dd></div>
		</dl>

		{#if tulos.upToDate}
			<p class="ok" data-testid="paivitys-ajan-tasalla">✓ {u.upToDate}</p>
		{:else}
			<p class="luokka" class:suuri={tulos.size === 'large'} data-testid="paivitys-luokka">
				<strong>{u.types[tulos.type ?? 'feature']}</strong> · {u.sizes[tulos.size ?? 'small']}
			</p>
			{#if !tulos.coversCurrent}<p class="varoitus" role="note">{u.notCovered}</p>{/if}
			<p class="muted">{tulos.size === 'large' ? u.largeLead : u.smallLead}</p>

			{#if varoitukset.length}
				<ul class="vaikutukset varoitukset" data-testid="paivitys-varoitukset">
					{#each varoitukset as w, i (i)}
						<li><span class="laji">{u.kinds[w.kind] ?? w.kind} · {w.version}</span> {kieli(w as unknown as Teksti)}</li>
					{/each}
				</ul>
			{/if}

			<h3>{u.effects}</h3>
			<ul class="julkaisut">
				{#each tulos.releases ?? [] as r (r.version)}
					<li>
						<strong>{r.version}</strong>{#if r.date} <span class="muted">{r.date}</span>{/if}
						<span>{kieli(r.summary)}</span>
					</li>
				{/each}
			</ul>
			{#if huomiot.length}
				<ul class="vaikutukset huomiot">
					{#each huomiot as w, i (i)}
						<li><span class="laji">{u.kinds[w.kind] ?? w.kind} · {w.version}</span> {kieli(w as unknown as Teksti)}</li>
					{/each}
				</ul>
			{/if}
			<p class="linkit">
				<a href={tulos.notesUrl} target="_blank" rel="noopener noreferrer">{u.readNotes} ↗</a>
				<a href={tulos.changelogUrl} target="_blank" rel="noopener noreferrer">{u.changelog} ↗</a>
				<a href={tulos.backupUrl} target="_blank" rel="noopener noreferrer">{u.backupLink} ↗</a>
			</p>

			<h3>{u.command}</h3>
			<p class="muted small">{shAsennus ? u.backupSh : u.backupCompose}</p>
			{#each tulos.commands ?? [] as k (k.method)}
				<div class="komento" data-method={k.method}>
					<div class="otsake">
						<span>{u.methods[k.method]}{#if k.method === tulos.installMethod} · <strong>{u.yours}</strong>{/if}</span>
						<button class="btn small" type="button" onclick={() => kopioi(k)}>{kopioitu === k.method ? u.copied : u.copy}</button>
					</div>
					<pre><code>{k.command}</code></pre>
				</div>
			{/each}
		{/if}
		<button class="btn" type="button" onclick={() => tarkista(true)} disabled={busy}>{busy ? u.checking : u.again}</button>
	{/if}
</section>

<style>
	.paivitykset h3 {
		margin: 1.2rem 0 0.4rem;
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
	.luokka {
		font-size: 1.05rem;
	}
	.luokka.suuri strong {
		color: var(--warn, #e0a030);
	}
	.varoitus {
		color: var(--warn, #e0a030);
	}
	.vaikutukset {
		list-style: none;
		padding: 0;
		margin: 0.6rem 0;
		display: grid;
		gap: 0.4rem;
	}
	.vaikutukset li {
		padding: 0.5rem 0.7rem;
		border-radius: 8px;
		background: color-mix(in srgb, currentColor 6%, transparent);
	}
	.varoitukset li {
		border-left: 3px solid var(--warn, #e0a030);
	}
	.laji {
		display: block;
		font-size: 0.8rem;
		opacity: 0.75;
	}
	.julkaisut {
		padding-left: 1.1rem;
		display: grid;
		gap: 0.3rem;
	}
	.julkaisut span:last-child {
		display: block;
	}
	.julkaisut .muted {
		margin-left: 0.5rem;
	}
	.linkit {
		display: flex;
		flex-wrap: wrap;
		gap: 1rem;
	}
	.komento {
		margin: 0.5rem 0;
	}
	.komento .otsake {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 0.5rem;
		font-size: 0.85rem;
	}
	.komento pre {
		margin: 0.3rem 0 0;
		padding: 0.6rem 0.7rem;
		border-radius: 8px;
		overflow-x: auto;
		background: color-mix(in srgb, currentColor 8%, transparent);
		white-space: pre-wrap;
		word-break: break-all;
		user-select: all;
	}
</style>
