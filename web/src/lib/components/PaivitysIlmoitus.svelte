<script lang="ts">
	// 0.31.0: ilmoitus uudesta versiosta. Ei pakota: Myöhemmin piilottaa, kunnes tulee taas uudempi versio.
	import { t } from '$lib/i18n';
	import { paivitys, type Julkaisu } from '$lib/paivitys.svelte';
	import Icon from '$lib/components/Icon.svelte';

	const T = $derived(t.paivitys);
	let auki = $state(false);
	let virhe = $state(false);
	const uusi = $derived(paivitys.uusi);
	const kieli = $derived((document.documentElement.lang || 'en').slice(0, 2));
	const JARJESTYS = ['removed', 'deprecated', 'security', 'added', 'changed', 'fixed'];

	async function avaa(): Promise<void> {
		auki = true;
		virhe = false;
		try {
			await paivitys.haeJulkaisut();
		} catch {
			virhe = true;
		}
	}

	function osiot(j: Julkaisu): [string, string[]][] {
		return Object.entries(j.osiot).sort(([a], [b]) => (JARJESTYS.indexOf(a) + 99) % 99 - ((JARJESTYS.indexOf(b) + 99) % 99));
	}

	function teksti(r: Record<string, string> | null | undefined): string {
		return (r && (r[kieli] ?? r.en)) || '';
	}

	const vaihe = $derived(paivitys.vaihe);
</script>

{#if uusi}
	<aside class="ilmoitus" role="status" data-paivitys-ilmoitus={paivitys.laji}>
		<Icon name="download" />
		<div class="teksti">
			<strong>{paivitys.laji === 'sivu' ? T.otsikkoSivu(uusi) : T.otsikkoSovellus(uusi)}</strong>
			<span class="muted">{paivitys.laji === 'sovellus' ? T.nykyinen(paivitys.oma) : paivitys.laji === 'flatpak' ? T.flatpakOhje : T.sivuOhje}</span>
			{#if vaihe}
				<span class="vaihe" data-paivitys-vaihe={vaihe.startsWith('virhe') ? 'virhe' : vaihe}>
					{vaihe === 'ladataan' ? T.ladataan : vaihe === 'asennetaan' ? T.asennetaan : vaihe === 'jarjestelma' ? T.jarjestelma : vaihe.startsWith('virhe') ? T.virhe(vaihe.slice(7)) : ''}
				</span>
			{/if}
		</div>
		<div class="napit">
			<button class="btn quiet" type="button" onclick={avaa} data-paivitys-uutta>{T.mitaUutta}</button>
			{#if paivitys.laji !== 'flatpak'}<button class="btn primary" type="button" onclick={() => paivitys.paivita()} disabled={vaihe === 'ladataan' || vaihe === 'asennetaan'} data-paivitys-paivita>
				{paivitys.laji === 'sovellus' ? T.paivita : T.lataaUudelleen}
			</button>{/if}
			<button class="btn quiet" type="button" onclick={() => paivitys.myohemmin()} data-paivitys-myohemmin>{T.myohemmin}</button>
		</div>
	</aside>
{/if}

{#if auki}
	<div class="tausta" role="presentation" onclick={() => (auki = false)}></div>
	<div class="dialogi" role="dialog" aria-modal="true" aria-labelledby="paivitys-otsikko" data-paivitys-muutokset>
		<header>
			<h2 id="paivitys-otsikko">{T.mitaUutta}</h2>
			<button class="btn quiet icon" type="button" onclick={() => (auki = false)} aria-label={T.sulje}><Icon name="close" /></button>
		</header>
		{#if virhe}
			<p class="muted">{T.eiTietoja}</p>
		{:else if !paivitys.julkaisut}
			<p class="muted">{t.app.loading}</p>
		{:else}
			{#if kieli !== 'en'}<p class="muted small">{T.englanniksi}</p>{/if}
			{#each paivitys.julkaisut as j (j.versio)}
				<section data-julkaisu={j.versio}>
					<h3>{j.versio} <span class="muted">{j.paiva}</span></h3>
					{#if teksti(j.yhteenveto)}<p>{teksti(j.yhteenveto)}</p>{/if}
					{#if j.varoitukset.length}
						<div class="varoitukset" data-julkaisu-varoitukset>
							<strong>{T.varoitukset}</strong>
							<ul>{#each j.varoitukset as v, i (i)}<li class:poisto={v.kind === 'removed'}>{v[kieli] ?? v.en}</li>{/each}</ul>
						</div>
					{/if}
					{#each osiot(j) as [nimi, kohdat] (nimi)}
						<h4 class:poisto={nimi === 'removed'} data-osio={nimi}>{T.osiot[nimi as keyof typeof T.osiot] ?? nimi}</h4>
						<ul>{#each kohdat as k, i (i)}<li>{k}</li>{/each}</ul>
					{/each}
				</section>
			{/each}
		{/if}
	</div>
{/if}

<style>
	.ilmoitus {
		position: fixed;
		left: 50%;
		bottom: calc(1rem + env(safe-area-inset-bottom));
		transform: translateX(-50%);
		z-index: 900;
		width: min(46rem, calc(100vw - 2rem));
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 0.4rem 0.8rem;
		align-items: start;
		padding: 0.9rem 1rem;
		border-radius: 0.8rem;
		background: var(--surface-2, #1b2230);
		box-shadow: 0 0.6rem 2rem rgba(0, 0, 0, 0.45);
	}
	.teksti {
		display: grid;
		gap: 0.2rem;
	}
	.napit {
		grid-column: 1 / -1;
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
		justify-content: flex-end;
	}
	.vaihe {
		font-size: 0.9rem;
	}
	.vaihe[data-paivitys-vaihe='virhe'] {
		color: var(--danger, #ff7b72);
	}
	.tausta {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.55);
		z-index: 950;
	}
	.dialogi {
		position: fixed;
		z-index: 960;
		left: 50%;
		top: 50%;
		transform: translate(-50%, -50%);
		width: min(44rem, calc(100vw - 2rem));
		max-height: calc(100vh - 4rem);
		overflow: auto;
		padding: 1.2rem 1.4rem;
		border-radius: 0.9rem;
		background: var(--surface, #111722);
	}
	.dialogi header {
		display: flex;
		justify-content: space-between;
		align-items: center;
	}
	h3 {
		margin: 1.2rem 0 0.3rem;
	}
	h4 {
		margin: 0.8rem 0 0.2rem;
		font-size: 0.95rem;
	}
	.poisto {
		color: var(--danger, #ff9b93);
	}
	ul {
		margin: 0.2rem 0;
		padding-left: 1.2rem;
	}
	li {
		margin: 0.2rem 0;
	}
	.varoitukset {
		margin: 0.6rem 0;
		padding: 0.6rem 0.8rem;
		border-radius: 0.5rem;
		background: rgba(232, 163, 61, 0.12);
	}
	.small {
		font-size: 0.85rem;
	}
</style>
