<script lang="ts">
	import { onMount } from 'svelte';
	import { clock } from '$lib/format';
	import { t } from '$lib/i18n';
	import { matka, paikallinen, taustaKatkaisee, type Lataus } from '$lib/matka.svelte';
	import { sized } from '$lib/api';
	import Icon from '$lib/components/Icon.svelte';
	import MatkaSoitin from '$lib/components/MatkaSoitin.svelte';

	// 1.15.0: lataukset ja "valmis matkalle". Sama näkymä verkossa (/lataukset) ja ilman verkkoa (sovelluksen
	// käynnistys ilman yhteyttä). Eheys tarkistetaan avattaessa (iOS voi poistaa tiedostoja muistin käydessä vähiin).
	let { offline = false }: { offline?: boolean } = $props();

	let soitettava = $state<Lataus | null>(null);
	const kotivalikossa = typeof window !== 'undefined' && (matchMedia('(display-mode: standalone)').matches || (navigator as { standalone?: boolean }).standalone === true);

	const valmiit = $derived(matka.lataukset.filter((l) => l.tila === 'valmis'));
	const puuttuvat = $derived(matka.lataukset.filter((l) => l.tila === 'puuttuu'));
	const kesken = $derived(matka.lataukset.filter((l) => !['valmis', 'puuttuu'].includes(l.tila)));
	const yhteensa = $derived(valmiit.reduce((s, l) => s + l.koko, 0));
	const jarjestys = $derived(
		[...matka.lataukset].sort((a, b) => (a.sarja ?? a.nimi).localeCompare(b.sarja ?? b.nimi, 'fi') || a.nimi.localeCompare(b.nimi, 'fi'))
	);

	onMount(() => {
		void matka.tarkista();
		void matka.paivitaTila();
	});

	function tilaTeksti(l: Lataus): string {
		const p = (x: number) => Math.min(99, Math.round(x * 100));
		switch (l.tila) {
			case 'palvelin':
				return t.matka.palvelimella(p(l.edistys));
			case 'jonossa':
				return t.matka.jonossa;
			case 'ladataan':
				return t.matka.latausTila(t.matka.koko(l.ladattu), t.matka.koko(l.koko), matka.nopeus ? t.matka.nopeus(matka.nopeus) : '');
			case 'pysaytetty':
				return l.tauko ? t.matka.tauolla : matka.verkossa ? t.matka.latausTila(t.matka.koko(l.ladattu), t.matka.koko(l.koko), '') : t.matka.odottaaVerkkoa;
			case 'virhe':
				return t.matka.virhe + (l.virhe ? ` (${l.virhe})` : '');
			case 'puuttuu':
				return t.matka.kadonnut;
			default:
				return [t.matka.koko(l.koko), l.katsottu ? t.matka.katsottu : l.kohta > 30 ? t.matka.jatkuu(clock(l.kohta)) : ''].filter(Boolean).join(' · ');
		}
	}
</script>

<section class="lataukset" aria-labelledby="lataukset-otsikko" data-lataukset>
	{#if offline}
		<h1 id="lataukset-otsikko">{t.matka.offlineOtsikko}</h1>
		<p class="muted">{t.matka.offlineOhje}</p>
	{:else}
		<h1 id="lataukset-otsikko">{t.matka.otsikko}</h1>
	{/if}

	{#if matka.lataukset.length === 0}
		<p class="muted" data-lataukset-tyhja>{t.matka.tyhja}</p>
	{:else}
		<div class="yhteenveto" data-valmis-matkalle>
			{#if matka.tarkistettu && valmiit.length}
				<p class="ok"><Icon name="check" />{t.matka.valmisMatkalle(valmiit.length, t.matka.koko(yhteensa))}</p>
			{/if}
			{#if puuttuvat.length}
				<p class="varoitus" role="alert">{t.matka.puuttuu(puuttuvat.length)}</p>
			{/if}
			{#if kesken.length}
				<p class="muted">{t.matka.kesken(kesken.length)}{#if taustaKatkaisee()}{' '}{t.matka.pidaAuki}{/if}</p>
			{/if}
		</div>
		<ul>
			{#each jarjestys as l (l.avain)}
				<li data-lataus={l.tila} data-lataus-avain={l.avain}>
					<div class="kuva">
						{#if l.juliste && l.tila === 'valmis'}
							<img src={paikallinen(l.juliste)} alt="" loading="lazy" />
						{:else if matka.natiivi && l.julisteUrl && matka.verkossa}
							<!-- 0.29.0: työpöytäsovellus: juliste palvelimelta (sovelluksen kansiota sivu ei lue). -->
							<img src={sized(l.julisteUrl, 80)} alt="" loading="lazy" />
						{:else}
							<Icon name={l.tyyppi === 'episode' ? 'series' : 'film'} size="1.6em" />
						{/if}
					</div>
					<div class="tiedot">
						{#if l.sarja}<span class="sarja">{l.sarja}</span>{/if}
						<span class="nimi">{l.nimi}</span>
						<span class="tila muted" data-lataus-tila>{tilaTeksti(l)}</span>
						{#if l.tila === 'ladataan' && l.koko}
							<progress max={l.koko} value={l.ladattu}></progress>
						{:else if l.tila === 'palvelin'}
							<progress max="1" value={l.edistys}></progress>
						{/if}
					</div>
					<div class="napit">
						{#if l.tila === 'valmis'}
							<button class="btn primary" type="button" onclick={() => (soitettava = l)} data-lataus-toista><Icon name="play" />{t.matka.toista}</button>
						{:else if !offline && (l.tila === 'pysaytetty' || l.tila === 'virhe' || l.tila === 'puuttuu')}
							<button class="btn" type="button" onclick={() => matka.jatka(l.avain)} data-lataus-jatka>{l.tila === 'puuttuu' ? t.matka.uudelleen : t.matka.jatka}</button>
						{:else if !offline && (l.tila === 'ladataan' || l.tila === 'palvelin' || l.tila === 'jonossa')}
							<button class="btn quiet" type="button" onclick={() => matka.pysayta(l.avain)} data-lataus-pysayta>{t.matka.pysayta}</button>
						{/if}
						<button class="btn quiet icon" type="button" onclick={() => matka.poista(l.avain)} aria-label={`${t.matka.poista}: ${l.nimi}`} title={t.matka.poista} data-lataus-poista>
							<Icon name="trash" />
						</button>
					</div>
				</li>
			{/each}
		</ul>
	{/if}

	{#if matka.tila}
		<p class="muted small" data-lataukset-tila>{t.matka.tila(t.matka.koko(matka.tila.kaytetty), t.matka.koko(Math.max(0, matka.tila.kiintio - matka.tila.kaytetty)))}</p>
	{/if}
	{#if matka.pysyva === false}
		<p class="muted small">{t.matka.eiPysyva}</p>
	{/if}
	{#if !kotivalikossa}
		<p class="muted small" data-kotivalikko-ohje>{taustaKatkaisee() ? t.matka.kotivalikko : t.matka.kotivalikkoMac}</p>
	{/if}
</section>

{#if soitettava}
	<MatkaSoitin lataus={soitettava} onclose={() => (soitettava = null)} />
{/if}

<style>
	.lataukset {
		display: grid;
		gap: 1rem;
		max-width: 52rem;
	}
	h1 {
		font-size: var(--fs-xl, 1.6rem);
	}
	.yhteenveto {
		display: grid;
		gap: 0.4rem;
	}
	.ok {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		color: var(--ok, #6fdc8c);
	}
	.varoitus {
		color: var(--danger, #ff8a8a);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.8rem;
	}
	li {
		display: grid;
		grid-template-columns: 3.6rem 1fr auto;
		gap: 0.8rem;
		align-items: center;
	}
	.kuva {
		width: 3.6rem;
		aspect-ratio: 2 / 3;
		border-radius: 0.4rem;
		background: var(--surface-2, rgba(255, 255, 255, 0.06));
		display: grid;
		place-items: center;
		overflow: hidden;
	}
	.kuva img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.tiedot {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}
	.sarja {
		font-size: var(--fs-s);
		opacity: 0.8;
	}
	.nimi {
		overflow-wrap: anywhere;
	}
	.tila {
		font-size: var(--fs-s);
	}
	progress {
		width: 100%;
		height: 0.4rem;
	}
	.napit {
		display: flex;
		gap: 0.4rem;
		align-items: center;
		flex-wrap: wrap;
		justify-content: flex-end;
	}
	.small {
		font-size: var(--fs-s);
	}
	@media (max-width: 30rem) {
		li {
			grid-template-columns: 3rem 1fr;
		}
		.kuva {
			width: 3rem;
		}
		.napit {
			grid-column: 1 / -1;
			justify-content: flex-start;
		}
	}
</style>
