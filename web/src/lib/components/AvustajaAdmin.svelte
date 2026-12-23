<script lang="ts">
	// 0.42.0: tekoälyavustaja ylläpidossa: ohjepaketti omaan tekoälytyökaluun ja valinnainen vain luku -kytkentä (MCP).
	// Kytkentä on oletuksena pois; sammutus poistaa tunnisteet. Uuden tunnisteen arvo näkyy vain kerran.
	import { onMount } from 'svelte';
	import { ApiError, del, get, post, put } from '$lib/api';
	import { ts } from '$lib/i18n/setup';

	type Tunniste = { id: string; name: string; created: string; expires: string; expired: boolean; lastUsed: string | null; calls: number };
	type Tila = { enabled: boolean; tokens: Tunniste[]; tools: { name: string; title: string }[]; version: string };

	const k = $derived(ts.avustaja);
	const osoite = typeof location === 'undefined' ? '/mcp' : `${location.origin}/mcp`;
	const JULKAISU = 'https://github.com/nrahkko/deplex/releases/latest/download';
	const OHJE = 'https://github.com/nrahkko/deplex/blob/main/docs/assistant.md';

	let tila = $state<Tila | null>(null);
	let nimi = $state('');
	let paivat = $state(90);
	let uusi = $state('');
	let kopioitu = $state('');
	let virhe = $state('');
	let kesken = $state(false);

	async function aja(f: () => Promise<Tila & { token?: string }>): Promise<void> {
		kesken = true;
		virhe = '';
		try {
			const r = await f();
			uusi = r.token ?? '';
			tila = r;
		} catch (e) {
			virhe = e instanceof ApiError && typeof e.data?.message === 'string' ? `${k.failed}: ${e.data.message}` : k.failed;
		} finally {
			kesken = false;
		}
	}
	async function luo(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		await aja(() => post('/api/admin/avustaja/tunnisteet', { name: nimi.trim(), days: paivat }));
		if (uusi) nimi = '';
	}
	async function poista(id: string): Promise<Tila> {
		await del(`/api/admin/avustaja/tunnisteet/${id}`);
		return get('/api/admin/avustaja');
	}
	async function kopioi(t: string): Promise<void> {
		try {
			await navigator.clipboard.writeText(t);
			kopioitu = t;
			setTimeout(() => (kopioitu = ''), 2500);
		} catch {
			/* ei leikepöytää (http): teksti on valittavissa */
		}
	}
	const pvm = (s: string): string => new Date(s).toLocaleDateString();

	onMount(() => aja(() => get('/api/admin/avustaja')));
</script>

{#snippet arvo(t: string, merkki: string)}
	<div class="arvo">
		<code data-avustaja-arvo={merkki}>{t}</code>
		<button class="btn small" type="button" onclick={() => kopioi(t)}>{kopioitu === t ? k.copied : k.copy}</button>
	</div>
{/snippet}

<section aria-labelledby="avustaja-otsikko" class="avustaja" data-testid="avustaja-admin">
	<h2 id="avustaja-otsikko">{k.title}</h2>
	<p class="muted">{k.lead}</p>

	<h3>{k.guideTitle}</h3>
	<p class="muted small">{k.guideText}</p>
	<ul>
		<li><a href="{JULKAISU}/deplex-assistant.md" rel="noopener">deplex-assistant.md</a> – {k.fileText}</li>
		<li><a href="{JULKAISU}/deplex-assistant.zip" rel="noopener">deplex-assistant.zip</a> – {k.fileSkill}</li>
	</ul>
	<p><a href={OHJE} target="_blank" rel="noopener">{k.guideLink}</a></p>

	<h3>{k.connectTitle}</h3>
	<p class="muted small">{k.connectText}</p>
	<p class="muted small">{k.connectWarn}</p>
	{#if virhe}<p class="virhe" role="alert">{virhe}</p>{/if}
	{#if tila}
		<label class="valinta">
			<input
				type="checkbox"
				checked={tila.enabled}
				disabled={kesken}
				onchange={(e) => { const enabled = e.currentTarget.checked; void aja(() => put('/api/admin/avustaja', { enabled })); }}
				data-avustaja-kytkin
			/>
			<span>{k.enable}</span>
		</label>
		{#if tila.enabled}
			<p class="muted small">{k.offRemoves}</p>
			<p>{k.address}</p>
			{@render arvo(osoite, 'osoite')}

			<h4>{k.tokens}</h4>
			{#if uusi}
				<div class="uusi" role="status" data-avustaja-uusi>
					<p><strong>{k.newToken}</strong></p>
					{@render arvo(uusi, 'tunniste')}
					<p class="muted small">{k.exampleText}</p>
					{@render arvo(`claude mcp add --transport http deplex ${osoite} --header "Authorization: Bearer ${uusi}"`, 'esimerkki')}
				</div>
			{/if}
			{#if tila.tokens.length === 0}<p class="muted small">{k.noTokens}</p>{/if}
			<ul class="tunnisteet">
				{#each tila.tokens as t (t.id)}
					<li data-avustaja-tunniste>
						<span>
							<strong>{t.name}</strong>
							<small class="muted">{t.expired ? k.expired : k.expires(pvm(t.expires))} · {t.lastUsed ? k.used(pvm(t.lastUsed), t.calls) : k.unused}</small>
						</span>
						<button class="btn quiet" type="button" disabled={kesken} onclick={() => aja(() => poista(t.id))} data-avustaja-mitatoi>{k.revoke}</button>
					</li>
				{/each}
			</ul>
			<form onsubmit={luo}>
				<label class="kentta">
					<span>{k.name}</span>
					<input class="input" type="text" bind:value={nimi} maxlength="60" required placeholder={k.namePlaceholder} data-avustaja-nimi />
				</label>
				<label class="kentta">
					<span>{k.valid}</span>
					<select class="input" bind:value={paivat} data-avustaja-paivat>
						{#each [7, 30, 90, 365] as p (p)}<option value={p}>{k.days(p)}</option>{/each}
					</select>
				</label>
				<button class="btn primary" type="submit" disabled={kesken || !nimi.trim()} data-avustaja-luo>{k.create}</button>
			</form>
			<details>
				<summary>{k.toolsTitle}</summary>
				<ul data-avustaja-tyokalut>{#each tila.tools as t (t.name)}<li><code>{t.name}</code> – {k.tools[t.name] ?? t.title}</li>{/each}</ul>
				<p class="muted small">{k.never}</p>
			</details>
		{/if}
	{/if}
</section>

<style>
	.avustaja, form, .uusi { display: grid; gap: 0.8rem; min-width: 0; }
	h3 { font-size: var(--fs-l); margin: 0.8rem 0 0; }
	h4, p, ul { margin: 0; }
	ul { padding-left: 1.2rem; }
	.arvo { display: flex; flex-wrap: wrap; align-items: center; gap: 0.6rem; min-width: 0; }
	.arvo code { flex: 1 1 16rem; min-width: 0; padding: 0.6rem 0.8rem; border-radius: 10px; background: color-mix(in srgb, currentColor 8%, transparent); overflow-wrap: anywhere; user-select: all; }
	.uusi { padding: 0.8rem 1rem; border: 1px solid var(--lichen); border-radius: 12px; }
	.valinta { display: flex; align-items: flex-start; gap: 0.6rem; cursor: pointer; }
	.kentta { display: grid; gap: 0.3rem; min-width: 0; }
	.kentta .input { width: 100%; min-width: 0; }
	.tunnisteet { list-style: none; padding: 0; display: grid; gap: 0.5rem; }
	.tunnisteet li { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.6rem; }
	.tunnisteet li > span { display: grid; min-width: 0; overflow-wrap: anywhere; }
	.virhe { color: var(--lingon); }
	form button { justify-self: start; }
	summary { cursor: pointer; }
	a { text-decoration: underline; text-underline-offset: 0.2em; }
</style>
