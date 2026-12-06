<script lang="ts">
	import { page } from '$app/state';
	import { ApiError, get, sized } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { CollectionDetail } from '$lib/types';
	import Poster from '$lib/components/Poster.svelte';

	// 1.2 (päätös 3.12.2026): kokoelma (TMDb-elokuvasarja) omana sivunaan, elokuvat julkaisujärjestyksessä.

	const id = $derived(page.params.id ?? '');

	let kokoelma = $state<CollectionDetail | null>(null);
	let status = $state<'loading' | 'ready' | 'missing' | 'error'>('loading');

	const tausta = $derived(kokoelma ? sized(kokoelma.backdrop, 1920) : undefined);
	const juliste = $derived(kokoelma ? sized(kokoelma.poster, 360) : undefined);

	async function load(kid: string): Promise<void> {
		status = 'loading';
		try {
			const r = await get<CollectionDetail>(`/api/kokoelmat/${kid}`);
			if (kid !== id) return;
			kokoelma = r;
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
	<title>{kokoelma?.name ? `${kokoelma.name} – ${session.appName}` : session.appName}</title>
</svelte:head>

{#if status === 'missing'}
	<div class="page top"><p class="notice">{t.item.notFound}</p></div>
{:else if status === 'error'}
	<div class="page top">
		<p class="notice error" role="alert">{t.app.offline}</p>
		<button class="btn" type="button" onclick={() => load(id)}>{t.app.retry}</button>
	</div>
{:else if status === 'ready' && kokoelma}
	<article class="kokoelma" data-kokoelma={kokoelma.id}>
		<header class="head" class:has-sky={!!tausta}>
			{#if tausta}
				<div class="sky" aria-hidden="true"><img src={tausta} alt="" /></div>
			{/if}
			<div class="page inner">
				{#if juliste}<img class="poster" src={juliste} alt="" />{/if}
				<div class="info">
					<h1 class="title-font">{kokoelma.name}</h1>
					<p class="facts">{t.kokoelma.maara(kokoelma.count)}{#if kokoelma.years}{' · '}{kokoelma.years}{/if}</p>
				</div>
			</div>
		</header>
		{#if kokoelma.overview}
			<section class="page about"><p class="overview">{kokoelma.overview}</p></section>
		{/if}
		<section class="page elokuvat">
			<h2>{t.kokoelma.elokuvat}</h2>
			<div class="grid">
				{#each kokoelma.items as item (item.id)}
					<Poster {item} fill width={260} />
				{/each}
			</div>
		</section>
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
		aspect-ratio: 2 / 3;
		border-radius: var(--radius);
		background: var(--night-1);
	}

	.head {
		position: relative;
		isolation: isolate;
		padding-top: 6.4rem;
	}

	.head.has-sky {
		min-height: min(52vh, 32rem);
		display: grid;
		align-items: end;
	}

	.sky {
		position: absolute;
		inset: 0;
		z-index: -1;
		overflow: hidden;
		mask-image: linear-gradient(180deg, #000 45%, transparent 100%);
	}

	.sky img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: center 25%;
		opacity: 0.5;
	}

	.inner {
		display: flex;
		align-items: end;
		flex-wrap: wrap;
		gap: 1.2rem clamp(1.2rem, 2.6vw, 2.4rem);
		padding-bottom: 2rem;
	}

	.poster {
		width: clamp(7rem, 5.5rem + 5vw, 11rem);
		aspect-ratio: 2 / 3;
		object-fit: cover;
		border-radius: var(--radius);
		box-shadow: 0 24px 50px -24px rgb(0 0 0 / 0.8);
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
		text-shadow: 0 2px 24px rgb(0 0 0 / 0.35);
	}

	.facts {
		color: var(--frost);
	}

	.about {
		max-width: 46rem;
		padding-bottom: 0.6rem;
	}

	.overview {
		font-family: var(--font-title);
		font-size: var(--fs-l);
		line-height: 1.6;
		color: var(--frost);
	}

	.elokuvat h2 {
		font-size: var(--fs-l);
		margin: 0.6rem 0 1rem;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
	}
</style>
