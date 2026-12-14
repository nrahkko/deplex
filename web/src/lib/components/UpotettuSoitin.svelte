<script lang="ts">
	// 0.34.0 (päätös 14.12.2026, C Linuxilla): työpöytäsovelluksen mpv toistaa tämän ikkunan alla. Sivu on toiston ajan
	// läpinäkyvä (luokka html.upotettu-toisto), ja nämä ohjaimet ovat kuvan päällä. Kohta, tauko ja raidat luetaan
	// sovellukselta (upotus_tila); komennot menevät sovellukselle (upotus_ohjaa).
	import { onMount } from 'svelte';
	import Icon from '$lib/components/Icon.svelte';
	import { language } from '$lib/format';
	import { t } from '$lib/i18n';
	import { ikkunaKoko, upotusOhjaa, type UpotusRaita, type UpotusTila } from '$lib/tyopoyta';

	let {
		tila,
		otsikko,
		alaotsikko = '',
		aaniNimet = [],
		tekstiNimet = [],
		onlopeta
	}: {
		tila: UpotusTila | null;
		otsikko: string;
		alaotsikko?: string;
		/** Palvelimen ääniraidat samassa järjestyksessä kuin tiedostossa (mpv:n aid = indeksi + 1). */
		aaniNimet?: string[];
		/** Erillisinä tiedostoina annetut tekstitykset samassa järjestyksessä kuin ne lisättiin mpv:lle. */
		tekstiNimet?: string[];
		onlopeta: () => void;
	} = $props();

	let nakyvissa = $state(true);
	let ajastin: ReturnType<typeof setTimeout> | undefined;
	let koko = $state(false);
	// Vedon aikana liukusäädin näyttää vedettävän kohdan, ei mpv:n kohtaa.
	let vedetaan = $state<number | null>(null);
	// Komennon jälkeen näytetään odotettu tila heti (seuraava tilakysely korjaa).
	let odotettuTauko = $state<boolean | null>(null);

	const aika = $derived(vedetaan ?? tila?.aika ?? 0);
	const kesto = $derived(tila?.kesto ?? 0);
	const tauolla = $derived(odotettuTauko ?? tila?.tauko ?? false);
	const valittuAani = $derived(tila?.aanet.find((a) => a.valittu)?.id ?? 0);
	const valittuTeksti = $derived(tila?.tekstit.find((a) => a.valittu)?.id ?? 0);

	$effect(() => {
		// Tilakysely vahvisti tauon: odotettu tila pois.
		if (tila && odotettuTauko !== null && tila.tauko === odotettuTauko) odotettuTauko = null;
	});

	// 0.34.2: raidan nimi samassa muodossa kuin kohdesivulla ("English, TRUEHD 7.1"). Tiedoston oma nimi
	// ("Surround 5.1") lisätään sulkuihin vain, jos se kertoo jotain, mitä kieli ja koodekki eivät jo kerro.
	const KOODEKIT: Record<string, string> = {
		truehd: 'TRUEHD', eac3: 'EAC3', ac3: 'AC3', dts: 'DTS', aac: 'AAC', flac: 'FLAC', opus: 'OPUS', mp3: 'MP3',
		vorbis: 'VORBIS', pcm_s16le: 'PCM', pcm_s24le: 'PCM', subrip: 'SRT', ass: 'ASS', ssa: 'SSA', webvtt: 'VTT',
		hdmv_pgs_subtitle: 'PGS', dvd_subtitle: 'VOBSUB', mov_text: 'TX3G', dvb_subtitle: 'DVB'
	};
	function kanavat(n: number | null | undefined): string | null {
		if (!n) return null;
		if (n === 1) return 'mono';
		if (n === 2) return 'stereo';
		return `${n - 1}.1`;
	}
	function nimiSivulta(r: UpotusRaita, aani: boolean): string | null {
		// Vain jos mpv näkee saman määrän raitoja kuin palvelin; muuten järjestys ei ole varma.
		if (aani) return aaniNimet.length === (tila?.aanet.length ?? -1) ? (aaniNimet[r.id - 1] ?? null) : null;
		if (!r.ulkoinen) return null;
		const k = (tila?.tekstit ?? []).filter((x) => x.ulkoinen).findIndex((x) => x.id === r.id);
		return k >= 0 ? (tekstiNimet[k] ?? null) : null;
	}

	function raidanNimi(r: UpotusRaita, aani: boolean): string {
		const sivulta = nimiSivulta(r, aani);
		if (sivulta) return sivulta;
		const kieli = language(r.kieli);
		const koodekki = r.koodekki ? (KOODEKIT[r.koodekki] ?? r.koodekki.toUpperCase()) : null;
		const tekniset = [koodekki, aani ? kanavat(r.kanavat) : null].filter(Boolean).join(' ');
		const perus = [kieli, tekniset].filter(Boolean).join(', ');
		const oma = r.nimi?.trim() ?? '';
		const turha = !oma || /^(surround|stereo|mono)\b/i.test(oma) || (kieli && oma.toLowerCase() === kieli.toLowerCase()) || oma.toLowerCase() === (r.kieli ?? '').toLowerCase();
		let nimi = perus || oma || `#${r.id}`;
		if (perus && !turha) nimi += ` (${oma})`;
		if (r.pakotettu) nimi += ` (${t.item.forcedTrack})`;
		return nimi;
	}

	function kello(s: number): string {
		if (!Number.isFinite(s) || s < 0) s = 0;
		const h = Math.floor(s / 3600);
		const m = Math.floor((s % 3600) / 60);
		const sek = Math.floor(s % 60);
		return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${String(sek).padStart(2, '0')}` : `${m}:${String(sek).padStart(2, '0')}`;
	}

	export function nayta(): void {
		nakyvissa = true;
		clearTimeout(ajastin);
		ajastin = setTimeout(() => {
			if (!tauolla) nakyvissa = false;
		}, 3000);
	}

	export function vaihdaTauko(): void {
		const uusi = !tauolla;
		odotettuTauko = uusi;
		upotusOhjaa({ laji: 'tauko', arvo: uusi });
		nayta();
	}

	export function siirry(sekunnit: number): void {
		upotusOhjaa({ laji: 'siirrySuhteellinen', arvo: sekunnit });
		nayta();
	}

	export function vaihdaKoko(): void {
		koko = !koko;
		ikkunaKoko(koko);
		nayta();
	}

	export function vaihdaMykistys(): void {
		upotusOhjaa({ laji: 'mykistys', arvo: !(tila?.mykistetty ?? false) });
		nayta();
	}

	function vedossa(e: Event): void {
		vedetaan = Number((e.currentTarget as HTMLInputElement).value);
		nayta();
	}

	function vedetty(e: Event): void {
		const v = Number((e.currentTarget as HTMLInputElement).value);
		upotusOhjaa({ laji: 'siirry', arvo: v });
		// Pidetään vedetty kohta, kunnes mpv on ehtinyt siirtyä.
		setTimeout(() => (vedetaan = null), 600);
	}

	function lopeta(): void {
		if (koko) ikkunaKoko(false);
		onlopeta();
	}

	onMount(() => {
		document.documentElement.classList.add('upotettu-toisto');
		nayta();
		return () => {
			clearTimeout(ajastin);
			document.documentElement.classList.remove('upotettu-toisto');
			if (koko) ikkunaKoko(false);
		};
	});
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="upotettu" class:piilossa={!nakyvissa} onmousemove={nayta} data-upotettu>
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<div class="kuva" onclick={vaihdaTauko} ondblclick={vaihdaKoko}></div>

	<div class="ylä">
		<button type="button" class="ikoni" onclick={lopeta} aria-label={t.player.back} data-upotettu-lopeta><Icon name="back" size="1.4em" /></button>
		<p class="nimi"><strong>{otsikko}</strong>{#if alaotsikko}<span>{alaotsikko}</span>{/if}</p>
	</div>

	{#if tila?.puskuroi}<div class="spinner" role="status" aria-label={t.app.loading}></div>{/if}

	<div class="ala">
		<div class="aikajana">
			<span class="kello" data-upotettu-aika>{kello(aika)}</span>
			<input
				type="range"
				min="0"
				max={Math.max(kesto, 1)}
				step="1"
				value={aika}
				aria-label={t.player.seek}
				oninput={vedossa}
				onchange={vedetty}
				data-upotettu-aikajana
			/>
			<span class="kello">−{kello(Math.max(0, kesto - aika))}</span>
		</div>
		<div class="napit">
			<button type="button" class="ikoni" onclick={() => siirry(-10)} aria-label={t.player.rewind}><Icon name="rewind" size="1.4em" /></button>
			<button type="button" class="ikoni iso" onclick={vaihdaTauko} aria-label={tauolla ? t.player.play : t.player.pause} data-upotettu-tauko={tauolla ? '1' : '0'}>
				<Icon name={tauolla ? 'play' : 'pause'} size="1.8em" />
			</button>
			<button type="button" class="ikoni" onclick={() => siirry(30)} aria-label={t.player.forward}><Icon name="forward" size="1.4em" /></button>
			<button type="button" class="ikoni" onclick={vaihdaMykistys} aria-label={tila?.mykistetty ? t.player.unmute : t.player.mute}>
				<Icon name={tila?.mykistetty ? 'volumeMute' : 'volume'} size="1.3em" />
			</button>
			<span class="vali"></span>
			{#if (tila?.aanet.length ?? 0) > 1}
				<label class="valinta">
					<Icon name="audio" />
					<select aria-label={t.player.audio} value={String(valittuAani)} onchange={(e) => upotusOhjaa({ laji: 'aani', arvo: Number(e.currentTarget.value) })} data-upotettu-aani>
						{#each tila?.aanet ?? [] as a (a.id)}<option value={String(a.id)}>{raidanNimi(a, true)}</option>{/each}
					</select>
				</label>
			{/if}
			{#if (tila?.tekstit.length ?? 0) > 0}
				<label class="valinta">
					<Icon name="subtitles" />
					<select aria-label={t.player.subtitles} value={String(valittuTeksti)} onchange={(e) => upotusOhjaa({ laji: 'teksti', arvo: Number(e.currentTarget.value) })} data-upotettu-teksti>
						<option value="0">{t.player.noSubtitles}</option>
						{#each tila?.tekstit ?? [] as x (x.id)}<option value={String(x.id)}>{raidanNimi(x, false)}</option>{/each}
					</select>
				</label>
			{/if}
			<button type="button" class="ikoni" onclick={vaihdaKoko} aria-label={koko ? t.player.exitFullscreen : t.player.fullscreen} data-upotettu-koko>
				<Icon name={koko ? 'fullscreenExit' : 'fullscreen'} size="1.3em" />
			</button>
		</div>
	</div>
</div>

<style>
	/* Toiston ajaksi koko sivu läpinäkyväksi: mpv piirtää kuvan ikkunan alle. visibility: hidden ei piirrä taustoja, ja
	   ohjaimet palauttavat näkyvyyden itselleen. */
	:global(html.upotettu-toisto),
	:global(html.upotettu-toisto body) {
		background: transparent !important;
	}
	:global(html.upotettu-toisto body *) {
		visibility: hidden;
	}
	:global(html.upotettu-toisto .upotettu),
	:global(html.upotettu-toisto .upotettu *) {
		visibility: visible;
	}

	.upotettu {
		position: fixed;
		inset: 0;
		z-index: 80;
		color: #f4f6f8;
		background: transparent;
	}

	.upotettu.piilossa {
		cursor: none;
	}

	.kuva {
		position: absolute;
		inset: 0;
	}

	.ylä,
	.ala {
		position: absolute;
		left: 0;
		right: 0;
		padding: 1rem 1.4rem;
		transition: opacity 0.25s;
	}

	.ylä {
		top: 0;
		display: flex;
		align-items: center;
		gap: 0.8rem;
		background: linear-gradient(rgb(0 0 0 / 0.65), transparent);
	}

	.ala {
		bottom: 0;
		display: grid;
		gap: 0.4rem;
		background: linear-gradient(transparent, rgb(0 0 0 / 0.75));
	}

	.piilossa .ylä,
	.piilossa .ala {
		opacity: 0;
		pointer-events: none;
	}

	.nimi {
		display: grid;
		margin: 0;
	}

	.nimi span {
		font-size: 0.9rem;
		opacity: 0.8;
	}

	.aikajana {
		display: flex;
		align-items: center;
		gap: 0.8rem;
	}

	.aikajana input {
		flex: 1;
		accent-color: var(--sun, #e8b44a);
	}

	.kello {
		font-variant-numeric: tabular-nums;
		font-size: 0.9rem;
		min-width: 4.2rem;
		text-align: center;
	}

	.napit {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.vali {
		flex: 1;
	}

	.ikoni {
		display: inline-grid;
		place-items: center;
		min-width: 2.6rem;
		min-height: 2.6rem;
		border: 0;
		border-radius: 999px;
		background: transparent;
		color: inherit;
		cursor: pointer;
	}

	.ikoni:hover,
	.ikoni:focus-visible {
		background: rgb(255 255 255 / 0.15);
	}

	.ikoni.iso {
		min-width: 3.2rem;
		min-height: 3.2rem;
	}

	.valinta {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
	}

	.valinta select {
		max-width: 14rem;
		padding: 0.3rem 0.5rem;
		border-radius: 8px;
		border: 1px solid rgb(255 255 255 / 0.25);
		background: rgb(0 0 0 / 0.55);
		color: inherit;
	}

	.spinner {
		position: absolute;
		top: 50%;
		left: 50%;
		width: 3rem;
		height: 3rem;
		margin: -1.5rem 0 0 -1.5rem;
		border: 3px solid rgb(255 255 255 / 0.25);
		border-top-color: #fff;
		border-radius: 50%;
		animation: pyori 0.9s linear infinite;
	}

	@keyframes pyori {
		to {
			transform: rotate(360deg);
		}
	}
</style>
