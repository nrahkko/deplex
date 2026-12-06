<script lang="ts">
	import { page } from '$app/state';
	import { ApiError, get, sized } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { PersonDetail } from '$lib/types';
	import Poster from '$lib/components/Poster.svelte';

	// 1.2 (päätös 3.12.2026): henkilösivu. Nimikkeet tulevat profiilin omalla tunnuksella: ikärajat ja kirjastot pätevät.

	type Nimike = PersonDetail['items'][number];

	const id = $derived(page.params.id ?? '');

	let henkilo = $state<PersonDetail | null>(null);
	let status = $state<'loading' | 'ready' | 'missing' | 'error'>('loading');
	let open = $state(false);

	const kuva = $derived(henkilo ? sized(henkilo.image, 360) : undefined);
	const initials = $derived(
		(henkilo?.name ?? '')
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0]?.toLocaleUpperCase('fi'))
			.join('')
	);

	const ryhmat = $derived.by(() => {
		const items = henkilo?.items ?? [];
		const on = (i: Nimike, ...tyypit: string[]) => i.tehtavat.some((x) => tyypit.includes(x));
		const muut = (i: Nimike) => i.tehtavat.some((x) => !['Actor', 'GuestStar', 'Director', 'Writer', 'Producer'].includes(x));
		return [
			{ avain: 'nayttelijana', otsikko: t.henkilo.nayttelijana, items: items.filter((i) => on(i, 'Actor', 'GuestStar')), roolit: true },
			{ avain: 'ohjaajana', otsikko: t.henkilo.ohjaajana, items: items.filter((i) => on(i, 'Director')), roolit: false },
			{ avain: 'kasikirjoittajana', otsikko: t.henkilo.kasikirjoittajana, items: items.filter((i) => on(i, 'Writer')), roolit: false },
			{ avain: 'tuottajana', otsikko: t.henkilo.tuottajana, items: items.filter((i) => on(i, 'Producer')), roolit: false },
			{ avain: 'muut', otsikko: t.henkilo.muut, items: items.filter(muut), roolit: false }
		].filter((r) => r.items.length);
	});

	async function load(personId: string): Promise<void> {
		status = 'loading';
		open = false;
		try {
			const r = await get<PersonDetail>(`/api/people/${personId}`);
			if (personId !== id) return;
			henkilo = r;
			status = 'ready';
		} catch (e) {
			status = e instanceof ApiError && (e.status === 404 || e.status === 400) ? 'missing' : 'error';
		}
	}

	$effect(() => {
		void session.me?.profile?.id;
		load(id);
	});
</script>

<svelte:head>
	<title>{henkilo ? `${henkilo.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

{#if status === 'missing'}
	<div class="page top"><p class="notice">{t.item.notFound}</p></div>
{:else if status === 'error'}
	<div class="page top">
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={() => load(id)}>{t.app.retry}</button>
	</div>
{:else if status === 'ready' && henkilo}
	<article class="henkilo" data-henkilo={henkilo.id}>
		<header class="page head">
			<span class="portrait">
				{#if kuva}<img src={kuva} alt="" />{:else}<span class="title-font">{initials}</span>{/if}
			</span>
			<div class="info">
				<h1 class="title-font">{henkilo.name}</h1>
				{#if henkilo.born || henkilo.birthplace}
					<p class="facts" data-henkilo-tiedot>
						{#if henkilo.born && henkilo.died}{t.henkilo.elinvuodet(henkilo.born, henkilo.died)}{:else if henkilo.born}{t.henkilo.syntynyt(henkilo.born)}{/if}{#if henkilo.born && henkilo.birthplace}{' · '}{/if}{henkilo.birthplace ?? ''}
					</p>
				{/if}
			</div>
		</header>

		{#if henkilo.overview}
			<section class="page about">
				<p class="overview" class:open>{henkilo.overview}</p>
				{#if henkilo.overview.length > 320}
					<button class="btn quiet" type="button" onclick={() => (open = !open)} aria-expanded={open}>{open ? t.henkilo.vahemman : t.henkilo.lisaa}</button>
				{/if}
			</section>
		{/if}

		{#if ryhmat.length}
			{#each ryhmat as r (r.avain)}
				<section class="page nimikkeet" data-henkilo-ryhma={r.avain}>
					<h2>{r.otsikko}</h2>
					<div class="grid">
						{#each r.items as item (item.id)}
							<div class="nimike">
								<Poster {item} fill width={260} />
								{#if r.roolit && item.rooli}<p class="rooli">{item.rooli}</p>{/if}
							</div>
						{/each}
					</div>
				</section>
			{/each}
		{:else}
			<section class="page"><p class="notice" data-henkilo-tyhja>{t.henkilo.eiNimikkeita}</p></section>
		{/if}
	</article>
{:else}
	<div class="page top" aria-busy="true"><div class="ghost"></div></div>
{/if}

<style>
	.top {
		padding-top: 6.4rem;
		display: grid;
		gap: 1rem;
		justify-items: start;
	}

	.ghost {
		width: 10rem;
		aspect-ratio: 1;
		border-radius: 50%;
		background: var(--night-1);
	}

	.head {
		display: flex;
		align-items: end;
		flex-wrap: wrap;
		gap: 1.2rem clamp(1.2rem, 2.6vw, 2.4rem);
		padding-top: 6.4rem;
		padding-bottom: 1.8rem;
	}

	.portrait {
		display: grid;
		place-items: center;
		width: clamp(7.5rem, 6rem + 6vw, 12rem);
		aspect-ratio: 1;
		flex: none;
		border-radius: 50%;
		overflow: hidden;
		background: linear-gradient(160deg, var(--night-3), var(--night-1));
		box-shadow: 0 24px 50px -24px rgb(0 0 0 / 0.8);
		font-size: var(--fs-2xl);
		color: var(--frost);
	}

	.portrait img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.info {
		display: grid;
		gap: 0.35rem;
		min-width: 0;
	}

	h1 {
		font-size: var(--fs-3xl);
		line-height: 1.05;
		overflow-wrap: anywhere;
	}

	.facts {
		color: var(--frost);
	}

	.about {
		max-width: 46rem;
		display: grid;
		gap: 0.6rem;
		justify-items: start;
		padding-bottom: 1rem;
	}

	.overview {
		font-family: var(--font-title);
		font-size: var(--fs-l);
		line-height: 1.6;
		color: var(--frost);
		white-space: pre-line;
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.overview.open {
		display: block;
	}

	.nimikkeet h2 {
		font-size: var(--fs-l);
		margin: 1.2rem 0 1rem;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
	}

	.nimike {
		display: grid;
		align-content: start;
		gap: 0.2rem;
		min-width: 0;
	}

	.rooli {
		margin: 0;
		font-size: 0.85rem;
		color: var(--frost);
		overflow-wrap: anywhere;
	}
</style>
