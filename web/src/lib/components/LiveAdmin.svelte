<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, get } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import { mbit, tavuAsteikko, tavut, type Sarja } from '$lib/kaavio';
	import type { LiveHistoria, LiveJakso, LiveNyt, ToistotapaRivi } from '$lib/types';
	import Toistotapa from './Toistotapa.svelte';
	import LiveKaavio from './LiveKaavio.svelte';

	// beta.69 (päätös 1.12.2026): Live. Montako toistoa on käynnissä, montako käyttäjää on paikalla ja paljonko dataa
	// kulkee — vain määriä, ei sitä, kuka katsoo tai mitä. Tilanne 5 s välein (ydin mittaa 10 s välein), historia
	// minuutti- ja päiväkoosteista. Ylläpitorajapinta toimii vain kotiverkossa ja meshissä: 401/403 lopettaa kyselyt,
	// jotta toistuvat estot eivät kerry CrowdSecille (beta.28).

	const JAKSOT: LiveJakso[] = ['24h', '7d', '30d', '12kk'];
	const TUNNIT = Array.from({ length: 24 }, (_, h) => h);

	let live = $state<LiveNyt | null>(null);
	let liveVirhe = $state(false);
	let paivitetty = $state<number | null>(null);
	let jakso = $state<LiveJakso>('24h');
	let historia = $state<LiveHistoria | null>(null);
	let historiaVirhe = $state(false);
	let historiaLataa = $state(false);
	let historiaAika = $state(Math.floor(Date.now() / 1000));
	let estetty = $state(false);

	const muoto = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(dateLocale, o);
	const KLO = muoto({ hour: '2-digit', minute: '2-digit' });
	const KLO_S = muoto({ hour: '2-digit', minute: '2-digit', second: '2-digit' });
	const PV_KLO = muoto({ weekday: 'short', day: 'numeric', month: 'numeric', hour: '2-digit', minute: '2-digit' });
	const PV = muoto({ weekday: 'short', day: 'numeric', month: 'numeric', year: 'numeric' });
	const PV_LYHYT = muoto({ day: 'numeric', month: 'numeric' });
	const VKP = muoto({ weekday: 'short' });
	const TUNTI = muoto({ hour: '2-digit' });
	const KK = muoto({ month: 'short' });
	const KK_V = muoto({ month: 'long', year: 'numeric' });
	const PVM = muoto({ day: 'numeric', month: 'numeric', year: 'numeric' });
	const AIKA = muoto({ dateStyle: 'short', timeStyle: 'short' });

	function estoTarkistus(e: unknown): void {
		if (e instanceof ApiError && (e.status === 401 || e.status === 403)) estetty = true;
	}

	// 0.41.0: käynnissä olevien toistojen tapa ja syyt (ei katsojaa eikä kohdetta).
	let tavat = $state<ToistotapaRivi[] | null>(null);
	async function haeTavat(): Promise<void> {
		try {
			tavat = (await get<{ toistot: ToistotapaRivi[] }>('/api/admin/live/toistotavat')).toistot;
		} catch {
			tavat = null;
		}
	}
	function tekniikka(r: ToistotapaRivi): string {
		const l = r.lahde;
		const v = l.video;
		const osat = [
			l.sailio?.toUpperCase(),
			v && [v.koodekki?.toUpperCase(), v.bittisyvyys ? `${v.bittisyvyys}-bit` : null, v.korkeus ? `${v.korkeus}p` : null, v.alue && v.alue !== 'SDR' ? v.alue : null].filter(Boolean).join(' '),
			l.aani && [l.aani.koodekki?.toUpperCase(), l.aani.kanavat ? `${l.aani.kanavat} ch` : null].filter(Boolean).join(' '),
			l.bittinopeus ? `${(l.bittinopeus / 1e6).toFixed(1)} Mbit/s` : null
		];
		return osat.filter(Boolean).join(' · ');
	}
	function muunnosTeksti(r: ToistotapaRivi): string {
		const m = r.muunnos;
		if (!m || r.tapa === 'DirectPlay') return '';
		const kuva = m.kuvaSellaisenaan ? t.live.sellaisenaan : m.video?.toUpperCase();
		const aani = m.aaniSellaisenaan ? t.live.sellaisenaan : m.aani?.toUpperCase();
		return [
			m.sailio?.toUpperCase(),
			kuva ? `${t.live.kuva} ${kuva}` : null,
			aani ? `${t.live.aani} ${aani}` : null,
			m.bittinopeus ? `${(m.bittinopeus / 1e6).toFixed(1)} Mbit/s` : null,
			m.laitteisto && m.laitteisto !== 'none' ? m.laitteisto : null
		]
			.filter(Boolean)
			.join(' · ');
	}

	async function haeLive(): Promise<void> {
		if (estetty) return;
		void haeTavat();
		try {
			live = await get<LiveNyt>('/api/admin/live');
			liveVirhe = false;
			paivitetty = Date.now();
		} catch (e) {
			liveVirhe = true;
			estoTarkistus(e);
		}
	}

	async function haeHistoria(): Promise<void> {
		if (estetty) return;
		const pyydetty = jakso;
		historiaLataa = true;
		try {
			const h = await get<LiveHistoria>(`/api/admin/live/historia?jakso=${pyydetty}`);
			if (pyydetty !== jakso) return;
			historia = h;
			historiaAika = Math.floor(Date.now() / 1000);
			historiaVirhe = false;
		} catch (e) {
			if (pyydetty === jakso) historiaVirhe = true;
			estoTarkistus(e);
		} finally {
			if (pyydetty === jakso) historiaLataa = false;
		}
	}

	function valitse(j: LiveJakso): void {
		if (j === jakso) return;
		jakso = j;
		haeHistoria();
	}

	onMount(() => {
		haeLive();
		haeHistoria();
		let kierros = 0;
		const ajastin = setInterval(() => {
			if (document.hidden || estetty) return;
			kierros++;
			haeLive();
			// Historia minuutin välein (24 h), pidemmät jaksot viiden minuutin välein.
			if (kierros % (jakso === '24h' ? 12 : 60) === 0) haeHistoria();
		}, 5000);
		const nakyvyys = () => {
			if (!document.hidden) haeLive();
		};
		document.addEventListener('visibilitychange', nakyvyys);
		return () => {
			clearInterval(ajastin);
			document.removeEventListener('visibilitychange', nakyvyys);
		};
	});

	function kesto(s: number): string {
		const m = Math.round(s / 60);
		return t.stats.hours(Math.floor(m / 60), m % 60);
	}

	const aika = (iso: string | null): string => (iso ? AIKA.format(new Date(iso)) : '');
	const mbitTeksti = (mbps: number): string => t.live.mbit(mbit(mbps * 1000));
	const lukuTeksti = (v: number): string => v.toLocaleString(dateLocale, { maximumFractionDigits: 2 });

	// ------------------------------------------------------------------ viimeinen tunti (10 s näytteet)

	const nyt = $derived(live?.nyt ?? null);
	const naytteet = $derived(live?.naytteet ?? []);
	const nx = $derived(naytteet.map((n) => n.t));
	const liveAlue = $derived<[number, number]>(nyt ? [nyt.t - 3600, nyt.t] : [0, 3600]);
	const datavirta = $derived<Sarja[]>([
		{ nimi: t.live.kotona, vari: 'a', arvot: naytteet.map((n) => n.kotiKbps / 1000) },
		{ nimi: t.live.ulkona, vari: 'b', arvot: naytteet.map((n) => n.ulosKbps / 1000) }
	]);
	const toistot = $derived<Sarja[]>([
		{ nimi: t.live.toistotSarja, vari: 'a', arvot: naytteet.map((n) => n.toistot) },
		{ nimi: t.live.kayttajatSarja, vari: 'b', arvot: naytteet.map((n) => n.kayttajat) }
	]);
	const nytLisa = $derived(
		nyt ? [nyt.tauolla ? t.live.tauolla(nyt.tauolla) : '', nyt.muunnokset ? t.live.muunnetaan(nyt.muunnokset) : ''].filter(Boolean).join(' · ') : ''
	);

	// ------------------------------------------------------------------ historia

	const hj = $derived<LiveJakso>(historia?.jakso ?? jakso);
	const paivittain = $derived(hj === '30d' || hj === '12kk');
	/** Viikon maanantai paikallisessa ajassa (unix s). */
	function maanantai(sek: number): number {
		const d = new Date(sek * 1000);
		d.setHours(0, 0, 0, 0);
		d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
		return d.getTime() / 1000;
	}
	const hAlue = $derived.by<[number, number]>(() => {
		if (hj === '24h') return [historiaAika - 86_400, historiaAika];
		if (hj === '7d') return [historiaAika - 7 * 86_400, historiaAika];
		const d = new Date(historiaAika * 1000);
		d.setHours(0, 0, 0, 0);
		const loppu = d.getTime() / 1000;
		return hj === '30d' ? [loppu - 29 * 86_400, loppu] : [maanantai(loppu - 364 * 86_400), loppu];
	});
	/** 12 kk: päivien huiput viikoittain (maanantaista alkaen); 365 päivän pistettä ei erota kapeasta kaaviosta. */
	type Piste = { t: number; toistot: number; kayttajat: number };
	const hPisteet = $derived.by<Piste[]>(() => {
		const rivit = historia?.rivit ?? [];
		if (hj !== '12kk') return rivit.map((r) => ({ t: r.t, toistot: r.toistot, kayttajat: r.kayttajat }));
		const viikot = new Map<number, Piste>();
		for (const r of rivit) {
			const t = maanantai(r.t);
			const v = viikot.get(t);
			if (v) {
				v.toistot = Math.max(v.toistot, r.toistot);
				v.kayttajat = Math.max(v.kayttajat, r.kayttajat);
			} else viikot.set(t, { t, toistot: r.toistot, kayttajat: r.kayttajat });
		}
		return [...viikot.values()].sort((a, b) => a.t - b.t);
	});
	const hVali = $derived(hj === '12kk' ? 7 * 86_400 : (historia?.valiS ?? 300));
	const hx = $derived(hPisteet.map((p) => p.t));
	const hToistot = $derived<Sarja[]>([
		{ nimi: t.live.toistotSarja, vari: 'a', arvot: hPisteet.map((p) => p.toistot) },
		{ nimi: t.live.kayttajatSarja, vari: 'b', arvot: hPisteet.map((p) => p.kayttajat) }
	]);
	function hTeksti(s: number): string {
		if (hj === '12kk') {
			const alku = new Date(s * 1000);
			const loppu = new Date((s + 6 * 86_400) * 1000);
			return typeof PVM.formatRange === 'function' ? PVM.formatRange(alku, loppu) : `${PVM.format(alku)}–${PVM.format(loppu)}`;
		}
		return (paivittain ? PV : PV_KLO).format(s * 1000);
	}

	/** Siirretty data lokeroittain: 24 h tunneittain, 7 ja 30 vrk päivittäin, 12 kk kuukausittain. Jakson alku osuu
	 *  yleensä kesken tunnin, päivän tai kuukauden, joten lokeroita on yksi enemmän (24 h → 25). Lokero ilman yhtään
	 *  riviä (palvelin ei ollut käynnissä tai seurantaa ei vielä ollut) on tyhjä, ei nolla. */
	type Lokero = { t: number; koti: number; ulos: number; rivit: number };
	function lokeronAlku(sek: number, j: LiveJakso): number {
		const d = new Date(sek * 1000);
		if (j === '24h') d.setMinutes(0, 0, 0);
		else d.setHours(0, 0, 0, 0);
		if (j === '12kk') d.setDate(1);
		return d.getTime() / 1000;
	}
	const lokerot = $derived.by<Lokero[]>(() => {
		if (!historia) return [];
		const j = historia.jakso;
		const maara = j === '24h' ? 25 : j === '7d' ? 8 : j === '30d' ? 30 : 13;
		const lista: Lokero[] = [];
		for (let k = maara - 1; k >= 0; k--) {
			const d = new Date(lokeronAlku(historiaAika, j) * 1000);
			if (j === '24h') d.setHours(d.getHours() - k);
			else if (j === '12kk') d.setMonth(d.getMonth() - k);
			else d.setDate(d.getDate() - k);
			lista.push({ t: d.getTime() / 1000, koti: 0, ulos: 0, rivit: 0 });
		}
		const kartta = new Map(lista.map((l) => [l.t, l]));
		for (const r of historia.rivit) {
			const l = kartta.get(lokeronAlku(r.t, j));
			if (l) {
				l.koti += r.kotiTavut;
				l.ulos += r.ulosTavut;
				l.rivit++;
			}
		}
		return lista;
	});
	const dataAsteikko = $derived(tavuAsteikko(lokerot.reduce((m, l) => Math.max(m, l.koti + l.ulos), 0)));
	const dataSarjat = $derived<Sarja[]>([
		{ nimi: t.live.kotona, vari: 'a', arvot: lokerot.map((l) => (l.rivit ? l.koti / dataAsteikko.jakaja : null)) },
		{ nimi: t.live.ulkona, vari: 'b', arvot: lokerot.map((l) => (l.rivit ? l.ulos / dataAsteikko.jakaja : null)) }
	]);
	function lokeroAkseli(s: number): string {
		const d = new Date(s * 1000);
		if (hj === '24h') return TUNTI.format(d);
		if (hj === '7d') return VKP.format(d);
		if (hj === '30d') return PV_LYHYT.format(d);
		return KK.format(d);
	}
	function lokeroTeksti(s: number): string {
		const d = new Date(s * 1000);
		if (hj === '24h') return `${PV_KLO.format(d)}–${KLO.format(new Date((s + 3600) * 1000))}`;
		if (hj === '12kk') return KK_V.format(d);
		return PV.format(d);
	}

	const tunnit = $derived.by<Sarja[]>(() => {
		const kartta = new Map((historia?.tunneittain ?? []).map((r) => [r.tunti, r.keskiarvo]));
		return [{ nimi: t.live.keskimaarin, vari: 'a', arvot: TUNNIT.map((h) => kartta.get(h) ?? null) }];
	});
</script>

<section class="live" aria-label={t.live.title} data-live>
	<p class="muted">{t.live.intro}</p>

	{#if estetty}
		<p class="notice" data-live-estetty>{t.settings.adminInternalOnly}</p>
	{:else if !live && liveVirhe}
		<p class="notice error">{t.live.failed}</p>
	{:else if !live || !nyt}
		<p class="muted">{t.app.loading}</p>
	{:else}
		<dl class="cards" data-live-nyt>
			<div data-live-toistot>
				<dt>{t.live.toistot}</dt>
				<dd><span class="arvo">{nyt.toistot}</span>{#if nytLisa}<span class="sub">{nytLisa}</span>{/if}</dd>
			</div>
			<div data-live-kayttajat>
				<dt>{t.live.kayttajat}</dt>
				<dd><span class="arvo">{nyt.kayttajat}</span><span class="sub">{t.live.laitteita(nyt.laitteet)}</span></dd>
			</div>
			<div data-live-datavirta>
				<dt>{t.live.datavirta}</dt>
				<dd>
					<span class="arvo">{mbitTeksti((nyt.kotiKbps + nyt.ulosKbps) / 1000)}</span>
					<span class="sub">{t.live.kotona} {mbit(nyt.kotiKbps)} · {t.live.ulkonaLyhyt} {mbit(nyt.ulosKbps)}</span>
				</dd>
			</div>
			<div data-live-tanaan>
				<dt>{t.live.tanaan}</dt>
				<dd>
					<span class="arvo">{tavut(live.tanaan.kotiTavut + live.tanaan.ulosTavut)}</span>
					<span class="sub">{t.live.katseluaika(kesto(live.tanaan.toistoS))} · {t.live.kayttajaa(live.tanaan.kayttajat)}</span>
				</dd>
			</div>
		</dl>
		{#if tavat && tavat.length > 0}
			<h3>{t.live.tavatOtsikko}</h3>
			<ul class="tavat" data-live-toistotavat>
				{#each tavat as r, i (i)}
					<li data-live-toistotapa={r.tapa}>
						<Toistotapa tapa={r.tapa as 'DirectPlay' | 'DirectStream' | 'Transcode'} syyt={r.muunnos?.syyt ?? null} />
						<span class="tekniikka">{tekniikka(r)}</span>
						{#if muunnosTeksti(r)}<span class="muunnos small">→ {muunnosTeksti(r)}</span>{/if}
						<span class="laite small muted">{[r.laite, r.tauolla ? t.live.tauolla(1) : null].filter(Boolean).join(' · ')}</span>
					</li>
				{/each}
			</ul>
		{/if}
		<p class="tila small" class:virhe={liveVirhe} data-live-tila>
			<span class="pallo" aria-hidden="true"></span>{liveVirhe ? t.live.failed : paivitetty ? t.live.paivitetty(KLO_S.format(paivitetty)) : ''}
		</p>

		<h3>{t.live.viimeTunti}</h3>
		<div class="ruudukko">
			<figure class="kortti" data-live-kaavio="datavirta">
				<figcaption>{t.live.datavirtaKaavio}</figcaption>
				<LiveKaavio
					nimi={t.live.datavirtaKaavio}
					laji="pinottu"
					x={nx}
					sarjat={datavirta}
					alue={liveAlue}
					vali={live.valiS}
					xTeksti={(s) => KLO_S.format(s * 1000)}
					arvoTeksti={mbitTeksti}
					yhteensa={t.live.yhteensa}
					taulukko={t.live.taulukko}
					sarakeX={t.live.aika}
					tyhja={t.live.ei}
				/>
			</figure>
			<figure class="kortti" data-live-kaavio="toistot">
				<figcaption>{t.live.toistotKaavio}</figcaption>
				<LiveKaavio
					nimi={t.live.toistotKaavio}
					laji="viiva"
					x={nx}
					sarjat={toistot}
					alue={liveAlue}
					vali={live.valiS}
					kokonaisluvut
					xTeksti={(s) => KLO_S.format(s * 1000)}
					arvoTeksti={lukuTeksti}
					taulukko={t.live.taulukko}
					sarakeX={t.live.aika}
					tyhja={t.live.ei}
				/>
			</figure>
		</div>
	{/if}

	{#if !estetty}
		<h3>{t.live.historia}</h3>
		<div class="filters" role="radiogroup" aria-label={t.live.historia}>
			{#each JAKSOT as j (j)}
				<button type="button" class="chip" role="radio" aria-checked={jakso === j} data-live-jakso={j} onclick={() => valitse(j)}>{t.live.jaksot[j]}</button>
			{/each}
		</div>

		{#if historiaVirhe && !historia}
			<p class="notice error">{t.live.failed}</p>
		{:else if !historia}
			<p class="muted">{t.app.loading}</p>
		{:else}
			{@const y = historia.yhteenveto}
			<dl class="cards" class:lataa={historiaLataa} data-live-yhteenveto>
				<div>
					<dt>{t.live.siirretty}</dt>
					<dd>
						<span class="arvo">{tavut(y.kotiTavut + y.ulosTavut)}</span>
						<span class="sub">{t.live.kotona} {tavut(y.kotiTavut)} · {t.live.ulkonaLyhyt} {tavut(y.ulosTavut)}</span>
					</dd>
				</div>
				<div>
					<dt>{t.live.katseluaikaa}</dt>
					<dd><span class="arvo">{kesto(y.toistoS)}</span></dd>
				</div>
				<div>
					<dt>{t.live.huippuToistot}</dt>
					<dd><span class="arvo">{y.huippuToistot}</span>{#if y.huippuToistotAika}<span class="sub">{aika(y.huippuToistotAika)}</span>{/if}</dd>
				</div>
				<div>
					<dt>{t.live.huippuData}</dt>
					<dd><span class="arvo">{mbitTeksti(y.huippuKbps / 1000)}</span>{#if y.huippuKbpsAika}<span class="sub">{aika(y.huippuKbpsAika)}</span>{/if}</dd>
				</div>
				<div>
					<dt>{t.live.paivanKayttajat}</dt>
					<dd><span class="arvo">{y.paivanKayttajat}</span><span class="sub">{t.live.paikallaEnintaan(y.huippuKayttajat)}</span></dd>
				</div>
			</dl>

			<div class="ruudukko">
				<figure class="kortti" data-live-kaavio="samanaikaiset">
					<figcaption>{t.live.samanaikaiset}</figcaption>
					<LiveKaavio
						nimi={t.live.samanaikaiset}
						laji="viiva"
						x={hx}
						sarjat={hToistot}
						alue={hAlue}
						vali={hVali}
						kokonaisluvut
						xTeksti={hTeksti}
						arvoTeksti={lukuTeksti}
						taulukko={t.live.taulukko}
						sarakeX={t.live.aika}
						tyhja={t.live.ei}
						lataa={historiaLataa}
					/>
				</figure>
				<figure class="kortti" data-live-kaavio="siirretty">
					<figcaption>{t.live.siirretty}, {dataAsteikko.yksikko}</figcaption>
					<LiveKaavio
						nimi={t.live.siirretty}
						laji="pylvaat"
						x={lokerot.map((l) => l.t)}
						sarjat={dataSarjat}
						pylvasTeksti={lokeroAkseli}
						xTeksti={lokeroTeksti}
						arvoTeksti={(v) => tavut(v * dataAsteikko.jakaja)}
						yhteensa={t.live.yhteensa}
						taulukko={t.live.taulukko}
						sarakeX={t.live.aika}
						tyhja={t.live.ei}
						lataa={historiaLataa}
					/>
				</figure>
				<figure class="kortti" data-live-kaavio="tunnit">
					<figcaption>{t.live.vuorokausi}</figcaption>
					<p class="selitys">{t.live.vuorokausiSelite}</p>
					<LiveKaavio
						nimi={t.live.vuorokausiSelite}
						laji="pylvaat"
						x={TUNNIT}
						sarjat={tunnit}
						pylvasTeksti={(h) => String(h)}
						tikitAlusta
						xTeksti={t.live.tunnit}
						arvoTeksti={lukuTeksti}
						taulukko={t.live.taulukko}
						sarakeX={t.live.tunti}
						tyhja={t.live.ei}
						lataa={historiaLataa}
					/>
				</figure>
			</div>
		{/if}
		<p class="muted small">{t.live.huomio}</p>
	{/if}
</section>

<style>
	.live {
		display: grid;
		gap: 1rem;
		min-width: 0;
	}

	h3 {
		font-size: var(--fs-m);
		margin: 0.8rem 0 0;
	}

	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
		gap: 0.8rem;
		margin: 0;
		transition: opacity 0.2s;
	}

	.cards.lataa {
		opacity: 0.55;
	}

	.cards div {
		background: var(--night-2, var(--night-3));
		border: 1px solid var(--line);
		border-radius: 0.8rem;
		padding: 0.8rem 1rem;
		min-width: 0;
	}

	.cards dt {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.cards dd {
		margin: 0.2rem 0 0;
		display: grid;
		gap: 0.15rem;
	}

	.arvo {
		font-size: var(--fs-l);
		font-weight: 650;
		color: var(--snow);
	}

	.sub {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.tila {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		margin: -0.4rem 0 0;
		color: var(--frost);
	}

	.pallo {
		width: 0.55rem;
		height: 0.55rem;
		border-radius: 50%;
		background: var(--frost);
		box-shadow: 0 0 0 3px color-mix(in srgb, var(--frost) 25%, transparent);
		animation: syke 2s ease-in-out infinite;
	}

	.tila.virhe .pallo {
		animation: none;
		opacity: 0.5;
	}

	@keyframes syke {
		50% {
			opacity: 0.35;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.pallo {
			animation: none;
		}
	}

	.ruudukko {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 24rem), 1fr));
		gap: 1rem;
	}

	.kortti {
		margin: 0;
		display: grid;
		gap: 0.5rem;
		align-content: start;
		min-width: 0;
		padding: 0.9rem 1rem 0.8rem;
		background: var(--night-2, var(--night-3));
		border: 1px solid var(--line);
		border-radius: 0.8rem;
	}

	figcaption {
		font-weight: 600;
		color: var(--snow);
	}

	.selitys {
		margin: -0.3rem 0 0;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.filters {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}

	.chip {
		border: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		padding: 0.35rem 0.9rem;
		border-radius: 999px;
		cursor: pointer;
	}

	.chip[aria-checked='true'] {
		background: var(--night-3);
		color: var(--snow);
		border-color: var(--frost);
	}

	.small {
		font-size: var(--fs-s);
	}
	.tavat {
		list-style: none;
		margin: 0 0 1rem;
		padding: 0;
		display: grid;
		gap: 0.5rem;
	}
	.tavat li {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 0.4rem 0.8rem;
		padding: 0.55rem 0.8rem;
		border: 1px solid var(--line, rgb(127 127 127 / 0.25));
		border-radius: 0.6rem;
	}
	.tekniikka {
		font-variant-numeric: tabular-nums;
	}
</style>
