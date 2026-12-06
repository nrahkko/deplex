<script lang="ts">
	import { aikaTikit, akseliLuku, kertymat, lahin, siisti, type Sarja, type Tikki } from '$lib/kaavio';

	// beta.69: Live-näkymän kaavio: viiva, pinottu alue tai pinotut pylväät. Yksi y-akseli. Selite aina, kun sarjoja
	// on useampi, ja viivojen päässä nimi ja arvo, kun ne eivät mene päällekkäin. Hiusviiva ja arvot hiirellä,
	// sormella ja nuolinäppäimillä; samat luvut taulukkona. Värit: tumma A #d28e05 / B #338ced, vaalea
	// A #c77d00 / B #257de0 (dataviz-tarkistin: kaikki teemojen pohjat läpäisevät, 1.12.2026).

	interface Props {
		/** Kaavion nimi ruudunlukijalle (näkyvä otsikko on kaavion yllä). */
		nimi: string;
		laji: 'viiva' | 'pinottu' | 'pylvaat';
		/** Aikakaaviossa unix-aika (s), pylväissä jakson alku. Nouseva järjestys. */
		x: number[];
		sarjat: Sarja[];
		/** Aikakaavion x-alue (unix s); oletus x:n ääripäät. */
		alue?: [number, number];
		/** Odotettu näyteväli (s): selvästi pidempi tauko katkaisee viivan. */
		vali?: number;
		/** Pylvään lyhyt merkintä akselille. */
		pylvasTeksti?: (x: number) => string;
		/** Pylväiden merkinnät ensimmäisestä alkaen (vuorokauden tunnit); oletus uusimmasta taaksepäin. */
		tikitAlusta?: boolean;
		/** Kohdan aika tooltipiin ja taulukkoon. */
		xTeksti: (x: number) => string;
		/** Arvo yksikköineen. */
		arvoTeksti: (v: number) => string;
		/** Akselin luku (oletus siisti luku). */
		akseliTeksti?: (v: number) => string;
		kokonaisluvut?: boolean;
		/** Pinotuissa: yhteissumman nimi tooltipiin ja taulukkoon. */
		yhteensa?: string;
		taulukko: string;
		sarakeX: string;
		tyhja?: string;
		korkeus?: number;
		/** Uudet tiedot latautuvat: edellinen kuva himmennettynä (ei hyppyä). */
		lataa?: boolean;
	}

	let {
		nimi,
		laji,
		x,
		sarjat,
		alue,
		vali,
		pylvasTeksti,
		tikitAlusta = false,
		xTeksti,
		arvoTeksti,
		akseliTeksti = akseliLuku,
		kokonaisluvut = false,
		yhteensa,
		taulukko,
		sarakeX,
		tyhja = '',
		korkeus = 168,
		lataa = false
	}: Props = $props();

	const YLA = 10;
	const ALA = 24;
	const OIKEA = 8;

	let leveys = $state(560);
	/** Osoitettu kohta x-arvona (ei indeksinä): live-kaavion siirtyessä osoitettu hetki pysyy paikallaan. */
	let valittu = $state<number | null>(null);
	let tipLeveys = $state(140);
	let taulukkoAuki = $state(false);
	let kosketusTimer: ReturnType<typeof setTimeout> | undefined;

	const pinottu = $derived(laji !== 'viiva');
	const kumul = $derived(pinottu ? kertymat(sarjat.map((s) => s.arvot)) : sarjat.map((s) => s.arvot));
	const maksimi = $derived(kumul.reduce((m, s) => s.reduce<number>((a, v) => (v !== null && v > a ? v : a), m), 0));
	const asteikko = $derived(siisti(maksimi, kokonaisluvut));
	const yTikit = $derived(Array.from({ length: Math.round(asteikko.yla / asteikko.askel) + 1 }, (_, i) => i * asteikko.askel));
	const VASEN = $derived(Math.max(24, Math.max(...yTikit.map((v) => akseliTeksti(v).length)) * 6.6 + 12));
	const pw = $derived(Math.max(40, leveys - VASEN - OIKEA));
	const ph = $derived(Math.max(40, korkeus - YLA - ALA));
	const ala = $derived<[number, number]>(alue ?? [x[0] ?? 0, x[x.length - 1] ?? 1]);
	const n = $derived(x.length);
	const kaista = $derived(n ? pw / n : pw);
	const onTietoa = $derived(sarjat.some((s) => s.arvot.some((v) => v !== null)));

	const yp = (v: number): number => YLA + ph - (Math.min(v, asteikko.yla) / asteikko.yla) * ph;
	const xp = (t: number): number => VASEN + ((t - ala[0]) / Math.max(1, ala[1] - ala[0])) * pw;
	const keski = (i: number): number => (laji === 'pylvaat' ? VASEN + kaista * (i + 0.5) : xp(x[i]));
	const kohta = $derived.by<number | null>(() => {
		if (valittu === null || !n) return null;
		if (laji === 'pylvaat') {
			const i = x.indexOf(valittu);
			return i >= 0 ? i : null;
		}
		return lahin(x, valittu);
	});

	/** Katkeamattomat jaksot indekseinä: null tai selvästi näyteväliä pidempi tauko katkaisee. */
	function jaksot(arvot: (number | null)[]): number[][] {
		const out: number[][] = [];
		let nyt: number[] = [];
		for (let i = 0; i < n; i++) {
			const v = arvot[i];
			const tauko = !!vali && nyt.length > 0 && x[i] - x[nyt[nyt.length - 1]] > vali * 2.5;
			if (v === null || v === undefined || tauko) {
				if (nyt.length) out.push(nyt);
				nyt = [];
			}
			if (v !== null && v !== undefined) nyt.push(i);
		}
		if (nyt.length) out.push(nyt);
		return out;
	}

	const piste = (i: number, v: number): string => `${xp(x[i]).toFixed(1)},${yp(v).toFixed(1)}`;

	const viivat = $derived(
		laji === 'pylvaat'
			? []
			: kumul.map((arvot, k) => {
					const js = jaksot(arvot);
					const pitkat = js.filter((j) => j.length > 1);
					const viiva = pitkat.map((j) => 'M' + j.map((i) => piste(i, arvot[i] ?? 0)).join('L')).join('');
					let pinta = '';
					if (laji === 'pinottu') {
						const alla = k ? kumul[k - 1] : null;
						pinta = pitkat
							.map((j) => {
								const yla = j.map((i) => piste(i, arvot[i] ?? 0));
								const pohja = [...j].reverse().map((i) => piste(i, alla ? (alla[i] ?? 0) : 0));
								return `M${yla.join('L')}L${pohja.join('L')}Z`;
							})
							.join('');
					}
					const yksin = js.filter((j) => j.length === 1).map((j) => j[0]);
					return { vari: sarjat[k].vari, viiva, pinta, yksin, arvot };
				})
	);

	/** Pylväs: 4 px pyöristys vain datan päässä, suora pohja. */
	function pylvas(x0: number, w: number, yt: number, yb: number, pyorea: boolean): string {
		const h = yb - yt;
		if (h <= 0.5) return '';
		const r = pyorea ? Math.min(4, w / 2, h) : 0;
		const f = (v: number) => v.toFixed(1);
		return `M${f(x0)},${f(yb)}V${f(yt + r)}Q${f(x0)},${f(yt)} ${f(x0 + r)},${f(yt)}H${f(x0 + w - r)}Q${f(x0 + w)},${f(yt)} ${f(x0 + w)},${f(yt + r)}V${f(yb)}Z`;
	}

	const pylvaat = $derived.by(() => {
		const osat: { vari: 'a' | 'b'; d: string; avain: string }[] = [];
		if (laji !== 'pylvaat') return osat;
		const w = Math.min(24, Math.max(2, kaista - 2));
		for (let i = 0; i < n; i++) {
			const x0 = keski(i) - w / 2;
			let ylin = -1;
			sarjat.forEach((s, k) => {
				if ((s.arvot[i] ?? 0) > 0) ylin = k;
			});
			let pohja = yp(0);
			sarjat.forEach((s, k) => {
				if ((s.arvot[i] ?? 0) <= 0) return;
				const yt = yp(kumul[k][i] ?? 0);
				const d = pylvas(x0, w, yt, pohja, k === ylin);
				if (d) osat.push({ vari: s.vari, d, avain: `${i}:${k}` });
				// 2 px pinnan väriä pinon osien väliin.
				pohja = yt - 2;
			});
		}
		return osat;
	});

	const xTikit = $derived.by<Tikki[]>(() => {
		const mahtuu = Math.max(2, Math.floor(pw / 64));
		if (laji !== 'pylvaat') return aikaTikit(ala[0], ala[1], mahtuu);
		if (!n || !pylvasTeksti) return [];
		const joka = Math.max(1, Math.ceil(n / mahtuu));
		const t: Tikki[] = [];
		if (tikitAlusta) {
			// Vuorokauden tunnit: 0, 6, 12, 18 … (jako tasaiseksi: 1, 2, 3, 4, 6, 8, 12).
			const askel = [1, 2, 3, 4, 6, 8, 12].find((a) => a >= joka) ?? 12;
			for (let i = 0; i < n; i += askel) t.push({ x: i, teksti: pylvasTeksti(x[i]) });
			return t;
		}
		// Uusin aina merkitty; siitä taaksepäin tasavälein.
		for (let i = n - 1; i >= 0; i -= joka) t.push({ x: i, teksti: pylvasTeksti(x[i]) });
		return t.reverse();
	});

	function viimeinen(arvot: (number | null)[]): number {
		let i = n - 1;
		while (i >= 0 && (arvot[i] === null || arvot[i] === undefined)) i--;
		return i;
	}

	/** Suorat nimet sarjojen päähän (vain kun sarjoja on useampi eivätkä nimet mene päällekkäin). */
	const paatteet = $derived.by(() => {
		const p: { teksti: string; x: number; y: number }[] = [];
		if (laji === 'pylvaat' || sarjat.length < 2 || !onTietoa) return p;
		for (let k = 0; k < sarjat.length; k++) {
			const i = viimeinen(kumul[k]);
			if (i < 0) return [];
			const teksti = `${sarjat[k].nimi} ${akseliTeksti(sarjat[k].arvot[i] ?? 0)}`;
			const yt = yp(kumul[k][i] ?? 0);
			if (laji === 'pinottu') {
				const yb = yp(k ? (kumul[k - 1][i] ?? 0) : 0);
				if (yb - yt >= 16) p.push({ teksti, x: xp(x[i]) - 8, y: (yt + yb) / 2 + 4 });
			} else {
				p.push({ teksti, x: xp(x[i]) - 10, y: yt - 9 < YLA + 10 ? yt + 18 : yt - 9 });
			}
		}
		for (let a = 0; a < p.length; a++) for (let b = a + 1; b < p.length; b++) if (Math.abs(p[a].y - p[b].y) < 14) return [];
		return p;
	});

	const summa = $derived(kohta === null ? 0 : sarjat.reduce((a, s) => a + (s.arvot[kohta] ?? 0), 0));
	const nayttaaSumman = $derived(!!yhteensa && pinottu && sarjat.length > 1);
	const tipX = $derived.by(() => {
		if (kohta === null) return 0;
		const px = keski(kohta);
		return px + 14 + tipLeveys <= leveys ? px + 14 : Math.max(0, px - 14 - tipLeveys);
	});
	/** Taulukko uusin ensin. */
	const rivit = $derived(Array.from({ length: n }, (_, i) => n - 1 - i));

	let svg = $state<SVGSVGElement>();

	function osoita(e: PointerEvent): void {
		if (!svg || !n) return;
		const px = e.clientX - svg.getBoundingClientRect().left;
		if (laji === 'pylvaat') valittu = x[Math.min(n - 1, Math.max(0, Math.floor((px - VASEN) / kaista)))];
		else valittu = x[lahin(x, ala[0] + ((px - VASEN) / pw) * (ala[1] - ala[0]))];
		clearTimeout(kosketusTimer);
		// Sormella arvot jäävät hetkeksi näkyviin noston jälkeen.
		if (e.pointerType === 'touch') kosketusTimer = setTimeout(() => (valittu = null), 3500);
	}

	function nappain(e: KeyboardEvent): void {
		if (!n) return;
		const i = kohta ?? n - 1;
		const uusi = e.key === 'ArrowLeft' ? i - 1 : e.key === 'ArrowRight' ? i + 1 : e.key === 'Home' ? 0 : e.key === 'End' ? n - 1 : null;
		if (uusi === null) return;
		e.preventDefault();
		valittu = x[Math.min(n - 1, Math.max(0, uusi))];
	}
</script>

<div class="kaavio" class:lataa>
	{#if sarjat.length > 1}
		<ul class="selite" aria-hidden="true">
			{#each sarjat as s, k (k)}
				<li><span class={`merkki ${laji === 'viiva' ? 'viivamerkki' : 'laatta'} ${s.vari}`}></span>{s.nimi}</li>
			{/each}
		</ul>
	{/if}
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div
		class="piirto"
		bind:clientWidth={leveys}
		role="group"
		aria-label={nimi}
		tabindex="0"
		onkeydown={nappain}
		onfocus={() => {
			if (valittu === null && n) valittu = x[n - 1];
		}}
		onblur={() => (valittu = null)}
	>
		<svg
			bind:this={svg}
			width={leveys}
			height={korkeus}
			viewBox={`0 0 ${leveys} ${korkeus}`}
			aria-hidden="true"
			onpointermove={osoita}
			onpointerdown={osoita}
			onpointerleave={(e) => {
				if (e.pointerType !== 'touch') valittu = null;
			}}
		>
			{#each yTikit as v (v)}
				<line class="ruutu" x1={VASEN} x2={VASEN + pw} y1={Math.round(yp(v)) + 0.5} y2={Math.round(yp(v)) + 0.5} />
				<text class="akseli" x={VASEN - 6} y={yp(v)} text-anchor="end" dominant-baseline="middle">{akseliTeksti(v)}</text>
			{/each}
			{#each xTikit as tk (tk.x)}
				{@const px = laji === 'pylvaat' ? keski(tk.x) : xp(tk.x)}
				<text class="akseli" x={px} y={YLA + ph + 16} text-anchor={px < VASEN + 16 ? 'start' : px > leveys - 16 ? 'end' : 'middle'}>{tk.teksti}</text>
			{/each}
			{#if laji === 'pylvaat' && kohta !== null}
				<rect class="korostus" x={VASEN + kaista * kohta} y={YLA} width={kaista} height={ph} rx="3" />
			{/if}
			{#each viivat as v, k (k)}
				{#if v.pinta}<path class={`pinta ${v.vari}`} d={v.pinta} />{/if}
			{/each}
			{#each viivat as v, k (k)}
				<path class={`viiva ${v.vari}`} d={v.viiva} />
				{#each v.yksin as i (i)}
					<circle class={`yksin ${v.vari}`} cx={xp(x[i])} cy={yp(v.arvot[i] ?? 0)} r="2.5" />
				{/each}
			{/each}
			{#each pylvaat as p (p.avain)}
				<path class={`pylvas ${p.vari}`} d={p.d} />
			{/each}
			{#if laji !== 'pylvaat' && kohta !== null}
				<line class="hius" x1={Math.round(xp(x[kohta])) + 0.5} x2={Math.round(xp(x[kohta])) + 0.5} y1={YLA} y2={YLA + ph} />
				{#each viivat as v, k (k)}
					{#if v.arvot[kohta] !== null && v.arvot[kohta] !== undefined}
						<circle class={`piste ${v.vari}`} cx={xp(x[kohta])} cy={yp(v.arvot[kohta] ?? 0)} r="4" />
					{/if}
				{/each}
			{:else if laji === 'viiva'}
				{#each viivat as v, k (k)}
					{@const i = viimeinen(v.arvot)}
					{#if i >= 0}<circle class={`piste ${v.vari}`} cx={xp(x[i])} cy={yp(v.arvot[i] ?? 0)} r="4" />{/if}
				{/each}
			{/if}
			{#if kohta === null}
				{#each paatteet as p, k (k)}
					<text class="paate" x={p.x} y={p.y} text-anchor="end">{p.teksti}</text>
				{/each}
			{/if}
			{#if !onTietoa && tyhja}
				<text class="tyhja" x={VASEN + pw / 2} y={YLA + ph / 2} text-anchor="middle" dominant-baseline="middle">{tyhja}</text>
			{/if}
		</svg>
		{#if kohta !== null}
			<div class="tooltip" style:left={`${tipX}px`} bind:clientWidth={tipLeveys} aria-hidden="true">
				<p class="tip-aika">{xTeksti(x[kohta])}</p>
				{#each sarjat as s, k (k)}
					{@const v = s.arvot[kohta]}
					<p class="tip-rivi">
						<span class={`avain ${s.vari}`}></span><strong>{v === null || v === undefined ? '–' : arvoTeksti(v)}</strong><span>{s.nimi}</span>
					</p>
				{/each}
				{#if nayttaaSumman}
					<p class="tip-rivi"><span class="avain"></span><strong>{arvoTeksti(summa)}</strong><span>{yhteensa}</span></p>
				{/if}
			</div>
		{/if}
	</div>
	<details bind:open={taulukkoAuki}>
		<summary>{taulukko}</summary>
		{#if taulukkoAuki}
			<div class="taulukko">
				<table>
					<thead>
						<tr>
							<th scope="col">{sarakeX}</th>
							{#each sarjat as s, k (k)}<th scope="col">{s.nimi}</th>{/each}
							{#if nayttaaSumman}<th scope="col">{yhteensa}</th>{/if}
						</tr>
					</thead>
					<tbody>
						{#each rivit as i (i)}
							<tr>
								<th scope="row">{xTeksti(x[i])}</th>
								{#each sarjat as s, k (k)}
									{@const v = s.arvot[i]}
									<td>{v === null || v === undefined ? '–' : arvoTeksti(v)}</td>
								{/each}
								{#if nayttaaSumman}<td>{arvoTeksti(sarjat.reduce((a, s) => a + (s.arvot[i] ?? 0), 0))}</td>{/if}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</details>
</div>

<style>
	.kaavio {
		--sarja-a: #d28e05;
		--sarja-b: #338ced;
		--pohja: var(--night-2, var(--night-3));
		display: grid;
		gap: 0.45rem;
		min-width: 0;
		transition: opacity 0.2s;
	}

	:global(:root[data-savy='vaalea']) .kaavio {
		--sarja-a: #c77d00;
		--sarja-b: #257de0;
	}

	.kaavio.lataa {
		opacity: 0.55;
	}

	.a {
		--c: var(--sarja-a);
	}

	.b {
		--c: var(--sarja-b);
	}

	.selite {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 0.3rem 1rem;
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.selite li {
		display: inline-flex;
		align-items: center;
		gap: 0.4rem;
	}

	.merkki {
		display: inline-block;
		background: var(--c);
	}

	.viivamerkki {
		width: 14px;
		height: 2px;
		border-radius: 1px;
	}

	.laatta {
		width: 10px;
		height: 10px;
		border-radius: 2px;
	}

	.piirto {
		position: relative;
		min-width: 0;
	}

	svg {
		display: block;
		overflow: visible;
		touch-action: pan-y;
		user-select: none;
	}

	.ruutu {
		stroke: var(--line);
		stroke-width: 1;
	}

	.akseli {
		fill: var(--frost);
		font-size: 11px;
		font-variant-numeric: tabular-nums;
	}

	.viiva {
		fill: none;
		stroke: var(--c);
		stroke-width: 2;
		stroke-linejoin: round;
		stroke-linecap: round;
	}

	.pinta {
		fill: var(--c);
		fill-opacity: 0.12;
	}

	.yksin,
	.pylvas {
		fill: var(--c);
	}

	.piste {
		fill: var(--c);
		stroke: var(--pohja);
		stroke-width: 2;
	}

	.korostus {
		fill: var(--line);
		opacity: 0.5;
	}

	.hius {
		stroke: var(--frost);
		stroke-width: 1;
		opacity: 0.7;
	}

	.paate {
		fill: var(--snow);
		font-size: 11.5px;
		font-weight: 600;
		paint-order: stroke;
		stroke: var(--pohja);
		stroke-width: 3px;
		stroke-linejoin: round;
	}

	.tyhja {
		fill: var(--frost);
		font-size: 13px;
	}

	.tooltip {
		position: absolute;
		top: 0;
		z-index: 2;
		pointer-events: none;
		min-width: 8rem;
		padding: 0.45rem 0.65rem;
		background: var(--night-3);
		border: 1px solid var(--line);
		border-radius: 0.5rem;
		box-shadow: 0 6px 18px rgb(0 0 0 / 0.28);
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.tooltip p {
		margin: 0;
	}

	.tip-aika {
		margin-bottom: 0.2rem !important;
	}

	.tip-rivi {
		display: flex;
		align-items: center;
		gap: 0.45rem;
		white-space: nowrap;
	}

	.tip-rivi strong {
		color: var(--snow);
		font-weight: 650;
	}

	.avain {
		display: inline-block;
		width: 12px;
		height: 2px;
		border-radius: 1px;
		background: var(--c, transparent);
	}

	summary {
		cursor: pointer;
		color: var(--frost);
		font-size: var(--fs-s);
		width: fit-content;
	}

	.taulukko {
		max-height: 16rem;
		overflow: auto;
		margin-top: 0.4rem;
	}

	table {
		width: 100%;
		border-collapse: collapse;
		font-size: var(--fs-s);
	}

	th,
	td {
		text-align: left;
		padding: 0.3rem 0.8rem 0.3rem 0;
		border-bottom: 1px solid var(--line);
		white-space: nowrap;
	}

	td {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}

	thead th {
		position: sticky;
		top: 0;
		background: var(--pohja);
		font-weight: 600;
	}
</style>
