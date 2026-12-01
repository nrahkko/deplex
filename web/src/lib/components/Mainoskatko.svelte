<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { get, sized } from '$lib/api';
	import { episodeCode } from '$lib/format';
	import { t } from '$lib/i18n';
	import { muista, muistettu, oletus, piirra, soita, TEEMAT, type Teema } from '$lib/katko';
	import type { GameItem, HomeResponse, Item } from '$lib/types';
	import Icon from './Icon.svelte';

	// beta.62 (päätös 11.11.2026, valinta A): mainoskatkon näkymä suorassa lähetyksessä. Katsoja avaa sen itse
	// (painike "Mainoskatko"); lähetys jatkuu taustalla sumennettuna ja mykistettynä. Tausta ja ääni tehdään
	// selaimessa (lib/katko.ts). "Muista valintani" tallentuu profiilille tälle laitteelle.

	let {
		profiili,
		automaatti,
		paluu = $bindable(true),
		autoKanava = false,
		alkuItsestaan = $bindable(true),
		onlopeta,
		onkurkista
	}: {
		profiili: string | undefined;
		/** beta.63: kanavan logon tunnistus. valmis = paluu itsestään mahdollinen; opettelee = malli kesken; ei = ei käytössä. */
		automaatti: 'valmis' | 'opettelee' | 'ei';
		paluu?: boolean;
		/** beta.66: tällä kanavalla katko voi alkaa itsestään (mitattu luotettavaksi); valinta näytetään vain silloin. */
		autoKanava?: boolean;
		alkuItsestaan?: boolean;
		onlopeta: () => void;
		onkurkista: (paalla: boolean) => void;
	} = $props();

	// Muistettu valinta luetaan kerran avattaessa (profiili ei vaihdu katkon aikana).
	const alku = muistettu(untrack(() => profiili));
	let teema = $state<Teema>((alku ?? oletus()).teema);
	let aani = $state((alku ?? oletus()).aani);
	let muistetaan = $state(alku !== null);
	paluu = (alku ?? oletus()).paluu;
	let kangas = $state<HTMLCanvasElement>();
	let sekunnit = $state(0);
	let esilla = $state(true);
	let kurkistetaan = $state(false);
	let jaksot = $state<Item[]>([]);
	let pelit = $state<{ url: string; nimi: string } | null>(null);
	let palaaNappi = $state<HTMLButtonElement>();
	const kosketus = typeof window !== 'undefined' && (window.matchMedia?.('(pointer: coarse)').matches ?? false);

	let piiloAjastin: ReturnType<typeof setTimeout> | undefined;
	let kurkistusAjastin: ReturnType<typeof setTimeout> | undefined;

	/** Valikko piiloutuu 10 s kuluttua, jotta tausta saa koko ruudun; liike tai näppäin tuo sen takaisin. */
	function herata(): void {
		esilla = true;
		clearTimeout(piiloAjastin);
		piiloAjastin = setTimeout(() => (esilla = false), 10_000);
	}

	$effect(() => {
		const k = kangas;
		const valittu = teema;
		if (!k) return;
		return piirra(k, valittu);
	});
	$effect(() => {
		if (!aani) return;
		return soita(teema);
	});
	$effect(() => {
		// Muistettu valinta seuraa muutoksia; valinnan poisto unohtaa sen.
		muista(profiili, muistetaan ? { teema, aani, paluu } : null);
	});

	function kurkista(): void {
		kurkistetaan = true;
		onkurkista(true);
		clearTimeout(kurkistusAjastin);
		kurkistusAjastin = setTimeout(() => {
			kurkistetaan = false;
			onkurkista(false);
		}, 5000);
	}

	const jaksonNimi = (i: Item): string =>
		i.type === 'episode' ? `${i.seriesName ?? ''} ${episodeCode(i.seasonNumber, i.indexNumber)}`.trim() : i.name;
	const aika = $derived(`${Math.floor(sekunnit / 60)}.${String(sekunnit % 60).padStart(2, '0')}`);

	onMount(() => {
		herata();
		palaaNappi?.focus();
		const kello = setInterval(() => sekunnit++, 1000);
		// Ehdotukset katkon ajaksi: kesken olevat ja seuraavat jaksot; puhelimella ja tabletilla myös pelit.
		get<HomeResponse>('/api/home')
			.then((h) => {
				const rivit = h.rows.filter((r) => r.kind === 'resume' || r.kind === 'nextup');
				const nahty = new Set<string>();
				jaksot = rivit
					.flatMap((r) => r.items)
					.filter((i) => (i.type === 'episode' || i.type === 'movie') && !nahty.has(i.id) && !!nahty.add(i.id))
					.slice(0, 4);
				const peli = h.rows.find((r) => r.kind === 'games');
				const eka = (peli?.items as unknown as GameItem[] | undefined)?.[0];
				if (peli && (peli.moreUrl || eka)) pelit = { url: peli.moreUrl ?? eka!.url, nimi: t.katko.peli };
			})
			.catch(() => {
				/* ehdotukset ovat lisä: katko toimii ilman niitä */
			});
		return () => {
			clearInterval(kello);
			clearTimeout(piiloAjastin);
			clearTimeout(kurkistusAjastin);
			onkurkista(false);
		};
	});
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="katko" class:kurkistus={kurkistetaan} data-mainoskatko={teema} onmousemove={herata} ontouchstart={herata} onkeydown={herata} onfocusin={herata}>
	{#if teema !== 'sumu'}<canvas bind:this={kangas} aria-hidden="true" data-katko-kangas></canvas>{/if}

	<p class="tila" class:pieni={!esilla} role="status" data-katko-tila>
		<span class="merkki">{t.katko.otsikko}</span><span class="kello">{aika}</span>
	</p>

	<section class="paneeli" class:piilossa={!esilla} aria-label={t.katko.otsikko} inert={!esilla}>
		<p class="vihje" data-katko-automaatti={automaatti}>
			{#if automaatti === 'valmis' && paluu}{t.katko.autoValmis}{:else if automaatti === 'opettelee'}{t.katko.autoOpettelee}{:else}{t.katko.vihje}{/if}
		</p>

		<div class="chips" role="radiogroup" aria-label={t.katko.tausta}>
			{#each TEEMAT as x (x)}
				<button type="button" role="radio" aria-checked={teema === x} class:on={teema === x} onclick={() => (teema = x)} data-katko-teema={x}>{t.katko.teemat[x]}</button>
			{/each}
		</div>
		<div class="valinnat">
			<label><input type="checkbox" bind:checked={aani} data-katko-aani /> {t.katko.aani}</label>
			<label class:himmea={automaatti !== 'valmis'}><input type="checkbox" bind:checked={paluu} disabled={automaatti !== 'valmis'} data-katko-paluu /> {t.katko.paluu}</label>
			{#if autoKanava}
				<label title={t.katko.alkuVihje}><input type="checkbox" bind:checked={alkuItsestaan} data-katko-alku /> {t.katko.alku}</label>
			{/if}
			<label title={t.katko.muistaVihje}><input type="checkbox" bind:checked={muistetaan} data-katko-muista /> {t.katko.muista}</label>
		</div>

		{#if jaksot.length || (kosketus && pelit)}
			<div class="ehdotukset" data-katko-ehdotukset>
				<p class="pieniotsikko">{t.katko.sillaValin}</p>
				<ul>
					{#each jaksot as i (i.id)}
						<li>
							<a href={`/katso/${i.id}?katko=1`} target="_blank" data-katko-jakso>
								{#if i.images.still ?? i.images.thumb ?? i.images.backdrop ?? i.images.poster}
									<img src={sized(i.images.still ?? i.images.thumb ?? i.images.backdrop ?? i.images.poster, 160)} alt="" loading="lazy" />
								{:else}<span class="tyhja" aria-hidden="true"><Icon name="play" /></span>{/if}
								<span class="nimi">{jaksonNimi(i)}</span>
							</a>
						</li>
					{/each}
					{#if kosketus && pelit}
						<li>
							<a href={pelit.url} target="_blank" rel="noopener noreferrer" data-katko-peli>
								<span class="tyhja" aria-hidden="true"><Icon name="grid" /></span>
								<span class="nimi">{pelit.nimi}</span>
							</a>
						</li>
					{/if}
				</ul>
			</div>
		{/if}

		<div class="napit">
			<button class="btn primary" type="button" bind:this={palaaNappi} onclick={onlopeta} data-katko-lopeta><Icon name="tv" />{t.katko.palaa}</button>
			<button class="btn" type="button" onclick={kurkista} disabled={kurkistetaan} data-katko-kurkista>{t.katko.kurkista}</button>
		</div>
	</section>
</div>

<style>
	.katko {
		position: absolute;
		inset: 0;
		z-index: 5;
		display: grid;
		place-items: end center;
		padding: clamp(0.8rem, 3vw, 2.5rem);
		transition: opacity 0.4s;
	}
	/* Kurkistus: tausta ja valikko väistyvät, lähetys näkyy (yhä mykistettynä). */
	.katko.kurkistus canvas,
	.katko.kurkistus .paneeli {
		opacity: 0;
		pointer-events: none;
	}
	canvas {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		transition: opacity 0.5s;
	}
	.tila {
		position: absolute;
		top: clamp(0.8rem, 3vw, 2rem);
		left: clamp(0.8rem, 3vw, 2rem);
		display: flex;
		align-items: center;
		gap: 0.6rem;
		margin: 0;
		padding: 0.35rem 0.8rem;
		border-radius: 999px;
		background: rgb(0 0 0 / 0.5);
		font-size: 0.95rem;
		transition: opacity 0.6s;
	}
	.tila.pieni {
		opacity: 0.55;
	}
	.kello {
		font-variant-numeric: tabular-nums;
		opacity: 0.8;
	}
	.paneeli {
		position: relative;
		display: grid;
		gap: 0.9rem;
		width: min(46rem, 100%);
		max-height: 100%;
		overflow: auto;
		padding: 1.1rem 1.2rem 1.2rem;
		border: 1px solid rgb(255 255 255 / 0.14);
		border-radius: 16px;
		background: rgb(8 12 20 / 0.78);
		backdrop-filter: blur(10px);
		transition:
			opacity 0.5s,
			transform 0.5s;
	}
	.paneeli.piilossa {
		opacity: 0;
		transform: translateY(1rem);
		pointer-events: none;
	}
	.vihje {
		margin: 0;
		opacity: 0.8;
		font-size: 0.92rem;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
	.chips button {
		padding: 0.5rem 0.95rem;
		border: 1px solid rgb(255 255 255 / 0.22);
		border-radius: 999px;
		background: transparent;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.chips button.on {
		border-color: var(--sun);
		background: color-mix(in srgb, var(--sun) 22%, transparent);
	}
	.valinnat {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem 1.4rem;
		font-size: 0.95rem;
	}
	.valinnat label {
		display: inline-flex;
		align-items: center;
		gap: 0.45rem;
		cursor: pointer;
	}
	.valinnat label.himmea {
		opacity: 0.55;
		cursor: default;
	}
	.pieniotsikko {
		margin: 0 0 0.45rem;
		font-size: 0.85rem;
		opacity: 0.75;
	}
	.ehdotukset ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(8.5rem, 1fr));
		gap: 0.6rem;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.ehdotukset a {
		display: grid;
		gap: 0.3rem;
		color: inherit;
		text-decoration: none;
	}
	.ehdotukset img,
	.tyhja {
		width: 100%;
		aspect-ratio: 16 / 9;
		border-radius: 8px;
		object-fit: cover;
		background: rgb(255 255 255 / 0.08);
	}
	.tyhja {
		display: grid;
		place-items: center;
	}
	.nimi {
		font-size: 0.85rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}
	.napit .btn {
		display: inline-flex;
		align-items: center;
		gap: 0.5rem;
	}
</style>
