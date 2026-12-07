<script lang="ts">
	import { get } from '$lib/api';
	import { t } from '$lib/i18n';
	import { kesto, kuukaudenNimi, kuvaUrl } from '$lib/kuvat';
	import type { Kuva } from '$lib/types';
	import Icon from './Icon.svelte';
	import KuvaKatselin from './KuvaKatselin.svelte';

	// 1.10: aikajana kuukausittain (uusin ensin). Kuukaudet haetaan sitä mukaa kuin ruudukkoa vieritetään
	// (tai katselin lähestyy ladattujen loppua). Lähde: oma aikajana, albumi tai henkilö.
	let { albumi = null, henkilo = null, immichUrl = null }: { albumi?: string | null; henkilo?: string | null; immichUrl?: string | null } = $props();

	type Kk = { kk: string; maara: number; kuvat: Kuva[] | null };

	let kuukaudet = $state<Kk[]>([]);
	let tila = $state<'ladataan' | 'valmis' | 'virhe'>('ladataan');
	let haussa = false;
	/** Kasvaa jokaisen haun jälkeen, jotta täyttötarkistus ajetaan uudelleen myös tyhjän kuukauden jälkeen. */
	let paivitys = $state(0);
	let auki = $state<number | null>(null);
	let vahti = $state<HTMLDivElement>();

	const kaikki = $derived(kuukaudet.flatMap((k) => k.kuvat ?? []));
	const lisaa = $derived(kuukaudet.some((k) => k.kuvat === null));

	function q(extra: Record<string, string> = {}): string {
		const p = new URLSearchParams(extra);
		if (albumi) p.set('albumi', albumi);
		if (henkilo) p.set('henkilo', henkilo);
		const s = p.toString();
		return s ? `?${s}` : '';
	}

	async function alusta(): Promise<void> {
		tila = 'ladataan';
		kuukaudet = [];
		try {
			const r = await get<{ kuukaudet: { kk: string; maara: number }[] }>(`/api/kuvat/aikajana${q()}`);
			kuukaudet = r.kuukaudet.map((k) => ({ ...k, kuvat: null }));
			tila = 'valmis';
			await seuraava();
		} catch {
			tila = 'virhe';
		}
	}

	/** Seuraava lataamaton kuukausi. */
	async function seuraava(): Promise<void> {
		if (haussa) return;
		const i = kuukaudet.findIndex((k) => k.kuvat === null);
		if (i < 0) return;
		haussa = true;
		try {
			const r = await get<{ kuvat: Kuva[] }>(`/api/kuvat/aikajana/kuukausi${q({ kk: kuukaudet[i].kk })}`);
			kuukaudet[i] = { ...kuukaudet[i], kuvat: r.kuvat };
		} catch {
			kuukaudet[i] = { ...kuukaudet[i], kuvat: [] };
		} finally {
			haussa = false;
		}
	}

	$effect(() => {
		void albumi;
		void henkilo;
		alusta();
	});

	$effect(() => {
		if (!vahti) return;
		const io = new IntersectionObserver(
			(e) => {
				if (e.some((x) => x.isIntersecting)) seuraava();
			},
			{ rootMargin: '800px 0px' }
		);
		io.observe(vahti);
		return () => io.disconnect();
	});

	// Vartija voi jäädä näkyviin seuraavankin kuukauden jälkeen (lyhyet kuukaudet): haetaan, kunnes ruutu täyttyy.
	$effect(() => {
		// Riippuvuudet ensin (varhainen paluu ei saa jättää niitä rekisteröimättä).
		const n = kaikki.length + paivitys;
		const loppuu = !lisaa;
		if (!vahti || loppuu || haussa || n < 0) return;
		const r = vahti.getBoundingClientRect();
		if (r.top < window.innerHeight + 800) seuraava().then(() => (paivitys += 1));
	});

	function avaa(id: string): void {
		auki = kaikki.findIndex((k) => k.id === id);
	}
</script>

{#if tila === 'virhe'}
	<p class="notice error" role="alert">{t.kuvat.virhe}</p>
	<button class="btn" type="button" onclick={alusta}>{t.app.retry}</button>
{:else if tila === 'ladataan'}
	<p class="muted">{t.app.loading}</p>
{:else if !kuukaudet.length}
	<p class="muted" data-kuvat-tyhja>{t.kuvat.tyhja}</p>
{:else}
	{#each kuukaudet as k (k.kk)}
		<section class="kk" data-kuukausi={k.kk}>
			<h2>{kuukaudenNimi(k.kk)} <span class="muted">· {t.kuvat.kuvia(k.maara)}</span></h2>
			{#if k.kuvat}
				<div class="ruudukko">
					{#each k.kuvat as kuva (kuva.id)}
						<button type="button" class="ruutu" onclick={() => avaa(kuva.id)} data-kuva={kuva.id} aria-label={kuva.video ? t.kuvat.katselin.video : t.kuvat.title}>
							<img src={kuvaUrl(kuva.id)} alt="" loading="lazy" decoding="async" />
							{#if kuva.video}
								<span class="video"><Icon name="play" size="0.9em" />{kesto(kuva.kesto)}</span>
							{/if}
							{#if kuva.suosikki}<span class="suosikki" aria-hidden="true"><Icon name="heart" size="0.9em" /></span>{/if}
						</button>
					{/each}
				</div>
			{:else}
				<div class="paikka" style={`height: ${Math.ceil(k.maara / 5) * 8}rem`}></div>
			{/if}
		</section>
	{/each}
	<div bind:this={vahti} class="vahti" aria-hidden="true"></div>
{/if}

{#if auki !== null && auki >= 0}
	<KuvaKatselin kuvat={kaikki} bind:index={auki} onclose={() => (auki = null)} onlisaa={() => seuraava()} {immichUrl} />
{/if}

<style>
	.kk {
		margin-top: 1.6rem;
	}

	h2 {
		font-size: var(--fs-m);
		margin: 0 0 0.6rem;
	}

	.ruudukko {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr));
		gap: 4px;
	}

	@media (max-width: 600px) {
		.ruudukko {
			grid-template-columns: repeat(3, 1fr);
			gap: 2px;
		}
	}

	.ruutu {
		position: relative;
		aspect-ratio: 1;
		padding: 0;
		border: 0;
		background: var(--night-2, #1b2230);
		overflow: hidden;
		cursor: pointer;
		border-radius: 4px;
		outline-offset: 2px;
	}

	.ruutu img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
		transition: transform 0.2s ease;
	}

	.ruutu:hover img,
	.ruutu:focus-visible img {
		transform: scale(1.04);
	}

	.video,
	.suosikki {
		position: absolute;
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		padding: 0.1rem 0.45rem;
		border-radius: 999px;
		background: rgb(0 0 0 / 0.6);
		color: #fff;
		font-size: var(--fs-xs);
	}

	.video {
		right: 0.35rem;
		bottom: 0.35rem;
	}

	.suosikki {
		left: 0.35rem;
		bottom: 0.35rem;
	}

	.paikka {
		max-height: 60vh;
	}

	.vahti {
		height: 1px;
	}
</style>
