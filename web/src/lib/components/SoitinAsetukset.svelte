<script lang="ts">
	import { ApiError, patch } from '$lib/api';
	import { t } from '$lib/i18n';
	import { getQuality, QUALITIES, setQuality, type Paikka, type Quality } from '$lib/quality';
	import { asetaSoitin, jarjestelma, valittuSoitin, tyopoyta, type Soitin } from '$lib/tyopoyta';
	import TyopoytaAsetukset from './TyopoytaAsetukset.svelte';
	import { session } from '$lib/session.svelte';
	import { soitin, type PlayerPrefs, type PlayerPrefsInput } from '$lib/soitin.svelte';
	import type { Me, SubtitleSize } from '$lib/types';

	// beta.33 (päätös 2.11.2026): Asetukset → Mediasoitin. Profiilin asetukset (kaikki laitteet, myös TV):
	// ääni- ja tekstityskieli, milloin tekstitys näytetään, tekstityksen ulkoasu ja seuraava jakso.
	// Kuvanlaatu on laitekohtainen (localStorage), erikseen kotona ja kodin ulkopuolella.

	// beta.59 (vaihtoehto C): `osa` = 'profiili' (Toisto-osio: kaikki paitsi kuvanlaatu), 'laite' (Tämä laite:
	// vain kuvanlaatu) tai 'kaikki'. `otsikko` = oma h2 (uusi asetussivu antaa osion otsikon itse).
	let {
		onnotice,
		osa = 'kaikki',
		otsikko = true
	}: { onnotice: (text: string) => void; osa?: 'kaikki' | 'profiili' | 'laite'; otsikko?: boolean } = $props();

	const SIZES: SubtitleSize[] = ['s', 'm', 'l', 'xl'];
	const MODES = ['smart', 'always', 'forced', 'off'] as const;
	const BACKGROUNDS = ['none', 'shadow', 'box'] as const;
	const COLORS = ['white', 'yellow'] as const;
	/** beta.42: tekstityksen nosto, prosenttia videon korkeudesta (sama lista kuin ytimessä). */
	const LIFTS = [0, 8, 16, 24] as const;

	let busy = $state(false);
	let error = $state('');
	let laatu = $state<Record<Paikka, Quality>>({ koti: getQuality('koti'), ulkona: getQuality('ulkona') });
	// 0.22.0: työpöytäsovelluksessa videon soitin (mpv tai tämä ikkuna), laitekohtainen kuten kuvanlaatu.
	const tp = tyopoyta();
	let videoSoitin = $state<Soitin | null>(valittuSoitin());
	// 0.34.0: mpv tässä ikkunassa (Linux), erillinen mpv-ikkuna, sivun oma soitin.
	const soittimet = $derived<[Soitin, string][]>([
		...(tp?.upotus ? [['upotettu', t.soitin.desktopEmbedded] as [Soitin, string]] : []),
		...(tp?.mpv ? [['mpv', t.soitin.desktopMpv] as [Soitin, string]] : []),
		['selain', t.soitin.desktopWindow]
	]);

	const prefs = $derived(soitin.prefs);
	const size = $derived<SubtitleSize>(session.me?.profile?.subtitleSize ?? 'm');
	const lift = $derived(prefs?.subtitleLift ?? 0);

	$effect(() => {
		soitin.load(session.me?.profile?.id ?? null);
	});

	const langName = (code: string) => t.item.languages[code] ?? code;

	async function change(muutos: Partial<PlayerPrefsInput>): Promise<void> {
		if (!prefs) return;
		const { subtitleSize: _s, options: _o, ...nyt } = prefs as PlayerPrefs;
		busy = true;
		error = '';
		try {
			await soitin.save({ ...nyt, ...muutos });
			onnotice(t.soitin.saved);
		} catch (e) {
			error = e instanceof ApiError && typeof e.data?.message === 'string' ? e.data.message : t.soitin.failed;
		} finally {
			busy = false;
		}
	}

	async function setSize(sz: SubtitleSize): Promise<void> {
		busy = true;
		try {
			session.set(await patch<Me>('/api/me/prefs', { subtitleSize: sz }));
			onnotice(t.soitin.saved);
		} catch {
			error = t.soitin.failed;
		} finally {
			busy = false;
		}
	}

	function setLaatu(paikka: Paikka, q: Quality): void {
		setQuality(q, paikka);
		laatu = { ...laatu, [paikka]: q };
		onnotice(t.soitin.saved);
	}

	/** beta.48: alkuteeman valinnan nimi (myös ylläpitäjän oletuksen kuvaukseen). */
	function alkuteemaNimi(v: string | undefined): string {
		if (!v || v === 'pois') return t.alkuteema.off;
		if (v === 'valmis') return t.alkuteema.builtin;
		if (v === 'satunnainen') return t.alkuteema.random;
		if (v.startsWith('video:')) return prefs?.options.alkuteemat?.find((x) => `video:${x.id}` === v)?.nimi ?? t.alkuteema.builtin;
		return v;
	}

	function qualityLabel(q: Quality): string {
		if (q === 'original') return t.player.qualityOriginal;
		if (q === '1080p') return t.player.quality1080;
		if (q === '720p') return t.player.quality720;
		if (q === '480p') return t.player.quality480;
		return t.player.qualityAuto;
	}
</script>

<section aria-labelledby={otsikko ? 'soitin' : undefined} data-soitin>
	{#if otsikko}<h2 id="soitin">{t.soitin.title}</h2>{/if}
	{#if osa === 'kaikki'}<p class="muted small">{t.soitin.intro}</p>{/if}
	{#if error}<p class="notice error" role="alert">{error}</p>{/if}

	{#if osa === 'laite'}
		<!-- beta.59: vain kuvanlaatu (Tämä laite) -->
	{:else if !prefs}
		<p class="muted">{t.app.loading}</p>
	{:else}
		<fieldset>
			<legend>{t.soitin.audio}</legend>
			<label class="field">
				<span>{t.soitin.audioLanguage}</span>
				<select class="input" disabled={busy} value={prefs.audioLanguage ?? 'orig'} data-aani
					onchange={(e) => change({ audioLanguage: (e.currentTarget as HTMLSelectElement).value })}>
					{#each prefs.options.languages as l (l)}<option value={l}>{langName(l)}</option>{/each}
					<option value="orig">{t.soitin.audioOriginal}</option>
				</select>
			</label>
			{#if prefs.audioLanguage2 !== undefined}
				<!-- beta.43.4 (päätös 7.11.2026): toinen kieli, oletus englanti. -->
				<label class="field">
					<span>{t.soitin.audioLanguage2}</span>
					<select class="input" disabled={busy || prefs.audioLanguage === 'orig'} value={prefs.audioLanguage2} data-aani2
						onchange={(e) => change({ audioLanguage2: (e.currentTarget as HTMLSelectElement).value })}>
						{#each prefs.options.languages.filter((l) => l !== prefs.audioLanguage) as l (l)}<option value={l}>{langName(l)}</option>{/each}
						<option value="none">{t.soitin.audioNone}</option>
					</select>
				</label>
			{/if}
			<p class="muted small">{prefs.audioLanguage2 !== undefined ? t.soitin.audioHint2 : t.soitin.audioHint}</p>
		</fieldset>

		<fieldset>
			<legend>{t.soitin.subtitles}</legend>
			<div class="chips" role="radiogroup" aria-label={t.soitin.subtitleMode} data-tekstitys-tila>
				{#each MODES as m (m)}
					<button type="button" role="radio" class="chip" aria-checked={prefs.subtitleMode === m} disabled={busy}
						onclick={() => change({ subtitleMode: m })} data-arvo={m}>{t.soitin.modes[m]}</button>
				{/each}
			</div>
			<label class="field">
				<span>{t.soitin.subtitleLanguage}</span>
				<select class="input" disabled={busy || prefs.subtitleMode === 'off'} value={prefs.subtitleLanguage} data-tekstitys-kieli
					onchange={(e) => change({ subtitleLanguage: (e.currentTarget as HTMLSelectElement).value })}>
					{#each prefs.options.languages as l (l)}<option value={l}>{langName(l)}</option>{/each}
				</select>
			</label>
		</fieldset>

		<fieldset>
			<legend>{t.soitin.appearance}</legend>
			<div class={`preview subs-bg-${prefs.subtitleBackground} subs-c-${prefs.subtitleColor}`} data-size={size} style:--nosto={lift} aria-hidden="true" data-testid="tekstitys-esikatselu">
				<span class="cue-sample">{t.soitin.sample}</span>
			</div>
			<p class="label">{t.settings.subtitleSize}</p>
			<div class="chips" role="radiogroup" aria-label={t.settings.subtitleSize} data-koko>
				{#each SIZES as sz (sz)}
					<button type="button" role="radio" class="chip" aria-checked={size === sz} disabled={busy} onclick={() => setSize(sz)} data-arvo={sz}>{t.settings.sizes[sz]}</button>
				{/each}
			</div>
			<p class="label">{t.soitin.background}</p>
			<div class="chips" role="radiogroup" aria-label={t.soitin.background} data-tausta>
				{#each BACKGROUNDS as b (b)}
					<button type="button" role="radio" class="chip" aria-checked={prefs.subtitleBackground === b} disabled={busy}
						onclick={() => change({ subtitleBackground: b })} data-arvo={b}>{t.soitin.backgrounds[b]}</button>
				{/each}
			</div>
			<p class="label">{t.soitin.color}</p>
			<div class="chips" role="radiogroup" aria-label={t.soitin.color} data-vari>
				{#each COLORS as c (c)}
					<button type="button" role="radio" class="chip" aria-checked={prefs.subtitleColor === c} disabled={busy}
						onclick={() => change({ subtitleColor: c })} data-arvo={c}>{t.soitin.colors[c]}</button>
				{/each}
			</div>
			<p class="label">{t.soitin.lift}</p>
			<div class="chips" role="radiogroup" aria-label={t.soitin.lift} data-tekstinosto>
				{#each LIFTS as n, i (n)}
					<button type="button" role="radio" class="chip" aria-checked={lift === n} disabled={busy}
						onclick={() => change({ subtitleLift: n })} data-arvo={n}>{t.soitin.lifts[i]}</button>
				{/each}
			</div>
			<p class="muted small">{t.soitin.liftHint}</p>
		</fieldset>

		<fieldset>
			<legend>{t.soitin.next}</legend>
			<label class="check">
				<input type="checkbox" checked={prefs.autoplayNext} disabled={busy} data-autoplay
					onchange={(e) => change({ autoplayNext: (e.currentTarget as HTMLInputElement).checked })} />
				<span>{t.soitin.autoplay}</span>
			</label>
			<p class="label">{t.soitin.countdown}</p>
			<div class="chips" role="radiogroup" aria-label={t.soitin.countdown} data-laskuri>
				{#each prefs.options.countdowns as n (n)}
					<button type="button" role="radio" class="chip" aria-checked={prefs.nextCountdown === n} disabled={busy || !prefs.autoplayNext}
						onclick={() => change({ nextCountdown: n })} data-arvo={n}>{t.soitin.seconds(n)}</button>
				{/each}
			</div>
		</fieldset>

		{#if prefs.options.skips}
			<!-- beta.46: mainoskatkojen (tallenteet) ja alkutunnusten ohitus. -->
			<fieldset>
				<legend>{t.soitin.skipping}</legend>
				<p class="label">{t.soitin.skipAds}</p>
				<div class="chips" role="radiogroup" aria-label={t.soitin.skipAds} data-ohita-mainokset>
					{#each prefs.options.skips as o (o)}
						<button type="button" role="radio" class="chip" aria-checked={(prefs.skipAds ?? 'ask') === o} disabled={busy}
							onclick={() => change({ skipAds: o })} data-arvo={o}>{t.soitin.skipModes[o]}</button>
					{/each}
				</div>
				<p class="label">{t.soitin.skipIntros}</p>
				<div class="chips" role="radiogroup" aria-label={t.soitin.skipIntros} data-ohita-alkutunnukset>
					{#each prefs.options.skips as o (o)}
						<button type="button" role="radio" class="chip" aria-checked={(prefs.skipIntros ?? 'ask') === o} disabled={busy}
							onclick={() => change({ skipIntros: o })} data-arvo={o}>{t.soitin.skipModes[o]}</button>
					{/each}
				</div>
				<p class="muted small">{t.soitin.skipHint}</p>
			</fieldset>
		{/if}

		{#if prefs.alkuteema !== undefined}
			<!-- beta.48: alkuteema ennen elokuvaa ja sarjan ensimmäistä jaksoa, ylläpitäjän tiedotteet. -->
			<fieldset data-alkuteema-asetus>
				<legend>{t.alkuteema.title}</legend>
				<label class="field">
					<span>{t.alkuteema.choice}</span>
					<select class="input" disabled={busy} value={prefs.alkuteema} data-alkuteema
						onchange={(e) => change({ alkuteema: (e.currentTarget as HTMLSelectElement).value })}>
						<option value="oletus">{t.alkuteema.default(alkuteemaNimi(prefs.options.alkuteemaOletus))}</option>
						<option value="pois">{t.alkuteema.off}</option>
						<option value="valmis">{t.alkuteema.builtin}</option>
						{#if prefs.options.alkuteemat?.length}
							<option value="satunnainen">{t.alkuteema.random}</option>
							{#each prefs.options.alkuteemat as v (v.id)}<option value={`video:${v.id}`}>{v.nimi}</option>{/each}
						{/if}
					</select>
				</label>
				<label class="check">
					<input type="checkbox" checked={prefs.tiedotteet ?? true} disabled={busy} data-tiedotteet
						onchange={(e) => change({ tiedotteet: (e.currentTarget as HTMLInputElement).checked })} />
					<span>{t.alkuteema.notices}</span>
				</label>
				<p class="muted small">{t.alkuteema.hint}</p>
			</fieldset>
		{/if}
	{/if}

	{#if osa !== 'profiili'}
	<fieldset>
		<legend>{t.soitin.quality}</legend>
		<div class="laatu">
			{#each [['koti', t.soitin.qualityHome], ['ulkona', t.soitin.qualityAway]] as [paikka, nimi] (paikka)}
				<label class="field">
					<span>{nimi}</span>
					<select class="input" value={laatu[paikka as Paikka]} data-laatu={paikka}
						onchange={(e) => setLaatu(paikka as Paikka, (e.currentTarget as HTMLSelectElement).value as Quality)}>
						{#each QUALITIES as q (q)}<option value={q}>{qualityLabel(q)}</option>{/each}
					</select>
				</label>
			{/each}
		</div>
		<p class="muted small">{t.soitin.qualityHint}</p>
	</fieldset>
	{#if tp?.mpv || tp?.upotus}
		<fieldset data-tyopoyta-soitin>
			<legend>{t.soitin.desktopPlayer}</legend>
			<div class="chips" role="radiogroup" aria-label={t.soitin.desktopPlayer}>
				{#each soittimet as [arvo, nimi] (arvo)}
					<button type="button" role="radio" class="chip" aria-checked={videoSoitin === arvo} data-arvo={arvo}
						onclick={() => { asetaSoitin(arvo); videoSoitin = arvo; onnotice(t.soitin.saved); }}>{nimi}</button>
				{/each}
			</div>
			<p class="muted small">{tp?.upotus ? t.soitin.desktopHintEmbedded : t.soitin.desktopHint}</p>
		</fieldset>
	{/if}
	{#if jarjestelma()}<TyopoytaAsetukset {onnotice} />{/if}
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 0.6rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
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

	.field {
		display: grid;
		gap: 0.35rem;
		max-width: 24rem;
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

	.check {
		display: flex;
		gap: 0.6rem;
		align-items: center;
	}

	/* Esikatselu on pieni 16:9-ruutu: teksti on ruudun alareunassa ja nousee valitun noston verran (--nosto = prosenttia korkeudesta). */
	.preview {
		position: relative;
		aspect-ratio: 16 / 9;
		width: min(100%, 34rem);
		overflow: hidden;
		border-radius: 10px;
		background:
			linear-gradient(160deg, rgb(70 110 140 / 0.9), rgb(20 30 45 / 0.95)),
			var(--night-2);
	}

	.cue-sample {
		position: absolute;
		left: 50%;
		bottom: calc(4% + var(--nosto, 0) * 1%);
		transform: translateX(-50%);
		width: max-content;
		max-width: 92%;
		padding: 0.1em 0.35em;
		line-height: 1.3;
		font-family: var(--font-ui);
		text-align: center;
		transition: bottom 0.2s ease;
	}

	.preview[data-size='s'] .cue-sample {
		font-size: 1.05rem;
	}
	.preview[data-size='m'] .cue-sample {
		font-size: 1.45rem;
	}
	.preview[data-size='l'] .cue-sample {
		font-size: 1.9rem;
	}
	.preview[data-size='xl'] .cue-sample {
		font-size: 2.5rem;
	}

	.laatu {
		display: flex;
		flex-wrap: wrap;
		gap: 1rem;
	}

	.laatu .field {
		min-width: 12rem;
	}
</style>
