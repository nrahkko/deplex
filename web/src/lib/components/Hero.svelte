<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { sized } from '$lib/api';
	import { blurhashUrl } from '$lib/blurhash';
	import { runtime } from '$lib/format';
	import { t } from '$lib/i18n';
	import type { Item } from '$lib/types';
	import Icon from './Icon.svelte';
	import RatingBadge from './RatingBadge.svelte';

	// beta.15: etusivun karuselli. Yksi nosto = sama näkymä kuin ennen; useampi vaihtuu
	// 8 sekunnin välein. Vaihto pysähtyy, kun kohdistus tai hiiri on nostossa, kosketuksesta
	// (20 s), piilotetulla välilehdellä, taukopainikkeesta ja kun liikettä on rajoitettu.
	let { items }: { items: Item[] } = $props();

	const INTERVAL = 8000;
	const TOUCH_PAUSE = 20_000;

	let index = $state(0);
	let paused = $state(false);
	let hover = $state(false);
	let focusWithin = $state(false);
	let touched = $state(false);
	let reduced = $state(false);
	let hidden = $state(false);
	let userMoved = $state(false);
	/** Ensimmäinen nosto näkyy heti; liukuma vasta vaihdossa. */
	let changed = $state(false);
	/** Ladattavat taustakuvat: nykyinen, aiemmin nähdyt ja seuraava (esilataus). */
	let wanted = $state<Set<string>>(new Set());
	let loadedIds = $state<Set<string>>(new Set());
	let touchTimer: ReturnType<typeof setTimeout> | undefined;
	let swipeX: number | null = null;

	const count = $derived(items.length);
	const current = $derived(items[Math.min(index, count - 1)]);
	const multi = $derived(count > 1);
	const rotating = $derived(multi && !paused && !reduced && !hover && !focusWithin && !touched && !hidden);
	const resume = $derived((current?.userData?.positionTicks ?? 0) > 0 && !current?.userData?.played);

	function go(i: number, byUser = true): void {
		if (!count) return;
		const next = ((i % count) + count) % count;
		if (next !== index) changed = true;
		index = next;
		if (byUser) userMoved = true;
	}

	$effect(() => {
		// Nykyinen ja seuraava ladataan; muut vasta vuorollaan (mobiilidata).
		if (!current) return;
		const next = items[(index + 1) % count];
		const preload = multi && next && loadedIds.has(current.id);
		untrack(() => {
			const ids = new Set(wanted);
			ids.add(current.id);
			if (preload) ids.add(next.id);
			if (ids.size !== wanted.size) wanted = ids;
		});
	});

	$effect(() => {
		if (!rotating) return;
		const timer = setTimeout(() => go(index + 1, false), INTERVAL);
		return () => clearTimeout(timer);
	});

	function onPointerDown(e: PointerEvent): void {
		if (e.pointerType !== 'touch') return;
		touched = true;
		clearTimeout(touchTimer);
		touchTimer = setTimeout(() => (touched = false), TOUCH_PAUSE);
	}

	function onTouchStart(e: TouchEvent): void {
		swipeX = e.touches[0]?.clientX ?? null;
	}

	function onTouchEnd(e: TouchEvent): void {
		if (swipeX == null || !multi) return;
		const dx = (e.changedTouches[0]?.clientX ?? swipeX) - swipeX;
		swipeX = null;
		if (Math.abs(dx) > 60) go(index + (dx < 0 ? 1 : -1));
	}

	function onFocusOut(e: FocusEvent): void {
		const to = e.relatedTarget as Node | null;
		if (!to || !(e.currentTarget as HTMLElement).contains(to)) focusWithin = false;
	}

	onMount(() => {
		const mq = matchMedia('(prefers-reduced-motion: reduce)');
		reduced = mq.matches;
		const onMq = () => (reduced = mq.matches);
		mq.addEventListener('change', onMq);
		const onVis = () => (hidden = document.visibilityState === 'hidden');
		document.addEventListener('visibilitychange', onVis);
		return () => {
			mq.removeEventListener('change', onMq);
			document.removeEventListener('visibilitychange', onVis);
			clearTimeout(touchTimer);
		};
	});
</script>

{#if current}
	<section
		class="hero"
		data-osa="nosto"
		aria-roledescription={multi ? 'karuselli' : undefined}
		aria-label={multi ? t.home.carousel : undefined}
		aria-labelledby={multi ? undefined : 'hero-title'}
		onmouseenter={() => (hover = true)}
		onmouseleave={() => (hover = false)}
		onfocusin={() => (focusWithin = true)}
		onfocusout={onFocusOut}
		onpointerdown={onPointerDown}
		ontouchstart={onTouchStart}
		ontouchend={onTouchEnd}
	>
		<div class="sky">
			{#each items as it (it.id)}
				{@const ph = blurhashUrl(it.images.backdropHash, 32, 18)}
				<div class="layer" class:on={it.id === current.id} style:background-image={ph ? `url(${ph})` : undefined} aria-hidden="true">
					{#if wanted.has(it.id) && it.images.backdrop}
						<img
							src={sized(it.images.backdrop, 1920)}
							alt=""
							class:loaded={loadedIds.has(it.id)}
							onload={() => (loadedIds = new Set(loadedIds).add(it.id))}
							fetchpriority={it.id === items[0].id ? 'high' : 'low'}
						/>
					{/if}
				</div>
			{/each}
		</div>
		{#key current.id}
			<div
				class="content"
				class:enter={multi && !reduced && changed}
				role={multi ? 'group' : undefined}
				aria-roledescription={multi ? 'nosto' : undefined}
				aria-label={multi ? t.home.slideLabel(index + 1, count, current.name) : undefined}
				aria-live={multi && userMoved && !rotating ? 'polite' : 'off'}
			>
				{#if current.images.logo}
					<h1 id="hero-title" class="logo"><img src={sized(current.images.logo, 520)} alt={current.name} /></h1>
				{:else}
					<h1 id="hero-title" class="title-font">{current.name}</h1>
				{/if}
				<p class="meta">
					{#if current.year}<span>{current.year}</span>{/if}
					<RatingBadge rating={current.officialRating} />
					{#if runtime(current.runtimeTicks)}<span>{runtime(current.runtimeTicks)}</span>{/if}
					{#if current.genres?.length}<span class="genres">{current.genres.slice(0, 3).join(', ')}</span>{/if}
				</p>
				{#if current.overview}<p class="overview">{current.overview}</p>{/if}
				<div class="actions">
					<a class="btn primary" href={`/katso/${current.id}`} data-autofocus>
						<Icon name="play" />{resume ? t.home.continue : t.home.watch}
					</a>
					<a class="btn" href={`/kohde/${current.id}`}>{t.home.details}</a>
				</div>
			</div>
		{/key}
		{#if multi}
			<div class="controls">
				<button class="arrow" type="button" onclick={() => go(index - 1)} aria-label={t.home.prev}><Icon name="chevronLeft" /></button>
				<div class="dots" role="group" aria-label={t.home.carousel}>
					{#each items as it, i (it.id)}
						<button
							type="button"
							class="dot"
							class:on={i === index}
							class:run={i === index && rotating}
							aria-label={t.home.slideLabel(i + 1, count, it.name)}
							aria-current={i === index ? 'true' : undefined}
							onclick={() => go(i)}
							onfocus={() => go(i)}
							style:--interval={`${INTERVAL}ms`}
						><span class="fill"></span></button>
					{/each}
				</div>
				<button class="arrow" type="button" onclick={() => go(index + 1)} aria-label={t.home.next}><Icon name="chevronRight" /></button>
				{#if !reduced}
					<button class="pause" type="button" onclick={() => (paused = !paused)} aria-pressed={paused} aria-label={paused ? t.home.resumeCarousel : t.home.pause}>
						{#if paused}
							<Icon name="play" size="0.9em" />
						{:else}
							<svg viewBox="0 0 24 24" width="0.9em" height="0.9em" aria-hidden="true"><rect x="6" y="5" width="4" height="14" rx="1" fill="currentColor" /><rect x="14" y="5" width="4" height="14" rx="1" fill="currentColor" /></svg>
						{/if}
					</button>
				{/if}
				<span class="count" aria-hidden="true">{t.home.slide(index + 1, count)}</span>
			</div>
		{/if}
		<div class="horizon" aria-hidden="true"></div>
	</section>
{/if}

<style>
	.hero {
		position: relative;
		min-height: min(78vh, 52rem);
		display: grid;
		align-items: end;
		align-content: end;
		gap: 1.4rem;
		padding: 7rem var(--gutter) 2.4rem;
		isolation: isolate;
	}

	.sky {
		position: absolute;
		inset: 0;
		z-index: -2;
		background-color: var(--night-1);
		overflow: hidden;
		/* Kuva liukuu yötaivaaseen: vasemmalta tekstin alta ja alhaalta horisonttiin. */
		mask-image: linear-gradient(180deg, #000 55%, transparent 100%);
	}

	.layer {
		position: absolute;
		inset: 0;
		background-size: cover;
		background-position: center;
		opacity: 0;
		transition: opacity 1.2s var(--ease);
	}

	.layer.on {
		opacity: 1;
	}

	.layer img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: center 30%;
		opacity: 0;
		transform: scale(1.04);
		transition:
			opacity 1.2s var(--ease),
			transform 6s var(--ease);
	}

	.layer img.loaded {
		opacity: 1;
		transform: none;
	}

	.sky::after {
		content: '';
		position: absolute;
		inset: 0;
		background:
			linear-gradient(90deg, var(--night-0) 0%, color-mix(in oklab, var(--night-0) 72%, transparent) 34%, transparent 70%),
			linear-gradient(0deg, var(--night-0) 0%, transparent 45%);
	}

	.content {
		max-width: 40rem;
		display: grid;
		gap: 0.9rem;
	}

	.content.enter {
		animation: rise 0.7s var(--ease) both;
	}

	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(0.6rem);
		}
	}

	h1 {
		font-size: var(--fs-3xl);
		line-height: 1.02;
		text-wrap: balance;
	}

	.logo img {
		max-height: 9rem;
		max-width: min(30rem, 80vw);
		object-fit: contain;
		object-position: left bottom;
	}

	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.55rem 1.1rem;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.overview {
		color: color-mix(in oklab, var(--snow) 86%, var(--frost));
		max-width: 34rem;
		display: -webkit-box;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
		margin-top: 0.4rem;
	}

	.controls {
		display: flex;
		align-items: center;
		gap: 0.35rem;
		min-width: 0;
	}

	.arrow,
	.pause {
		display: grid;
		place-items: center;
		width: 2.2rem;
		height: 2.2rem;
		border-radius: 50%;
		border: 1px solid color-mix(in oklab, var(--snow) 18%, transparent);
		background: color-mix(in oklab, var(--night-0) 50%, transparent);
		color: var(--snow);
		flex: none;
	}

	.pause {
		margin-left: 0.4rem;
	}

	.arrow:hover,
	.pause:hover,
	.arrow:focus-visible,
	.pause:focus-visible {
		border-color: var(--sun);
	}

	.dots {
		display: flex;
		align-items: center;
		gap: 0.1rem;
		min-width: 0;
	}

	.dot {
		position: relative;
		width: 1.6rem;
		height: 2.2rem;
		padding: 0;
		border: 0;
		background: none;
		flex: none;
	}

	.dot .fill {
		position: absolute;
		left: 0.25rem;
		right: 0.25rem;
		top: calc(50% - 2px);
		height: 4px;
		border-radius: 2px;
		background: color-mix(in oklab, var(--snow) 28%, transparent);
		overflow: hidden;
	}

	.dot.on .fill {
		background: color-mix(in oklab, var(--sun) 40%, transparent);
	}

	.dot.on .fill::after {
		content: '';
		position: absolute;
		inset: 0;
		background: var(--sun);
	}

	/* Täyttyvä palkki näyttää, milloin nosto vaihtuu. */
	.dot.run .fill::after {
		transform-origin: left;
		animation: fill var(--interval) linear both;
	}

	@keyframes fill {
		from {
			transform: scaleX(0);
		}
	}

	.dot:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: -2px;
		border-radius: 4px;
	}

	.count {
		margin-left: 0.5rem;
		color: var(--frost);
		font-size: var(--fs-xs);
		font-variant-numeric: tabular-nums;
	}

	/* Horisontti: kaamoksen keskipäivän valo juuri horisontin alla. */
	.horizon {
		position: absolute;
		left: 0;
		right: 0;
		bottom: 0;
		height: 1px;
		z-index: -1;
		background: linear-gradient(90deg, transparent, var(--sun) 22%, color-mix(in oklab, var(--sun) 70%, white) 50%, var(--sun) 78%, transparent);
		box-shadow:
			0 0 18px 2px var(--sun-soft),
			0 -30px 80px 10px var(--sun-soft);
		opacity: 0.85;
	}

	@media (max-width: 640px) {
		.hero {
			min-height: 72vh;
			padding-top: 5rem;
			gap: 1rem;
		}

		.overview {
			-webkit-line-clamp: 2;
			line-clamp: 2;
		}

		.arrow,
		.count {
			display: none;
		}

		.dot {
			width: 1.3rem;
		}
	}

	@media (prefers-reduced-motion: reduce) {
		.layer,
		.layer img {
			transition: none;
			transform: none;
		}
	}
</style>
