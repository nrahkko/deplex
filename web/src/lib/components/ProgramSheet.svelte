<script lang="ts">
	import { tick } from 'svelte';
	import { goto } from '$app/navigation';
	import { ApiError, del, post } from '$lib/api';
	import { t, timeOfDay } from '$lib/i18n';
	import { isOnAir, livetv } from '$lib/livetv.svelte';
	import type { Program } from '$lib/types';
	import CastButton from './CastButton.svelte';
	import Icon from './Icon.svelte';

	// Ohjelman tiedot ja toiminnot: katso, tallenna, tallenna sarja, telkkariin.

	let { onchange }: { onchange?: (p: Program) => void } = $props();

	let dialog = $state<HTMLDialogElement>();
	let program = $state<Program | null>(null);
	let channelName = $state('');
	let busy = $state(false);
	let failed = $state(false);
	let folder = $state(false);

	export async function show(p: Program, channel: string): Promise<void> {
		program = p;
		channelName = channel;
		failed = false;
		dialog?.showModal();
		await tick();
		dialog?.querySelector<HTMLElement>('[data-autofocus]')?.focus();
	}

	const now = $derived(Date.now());
	const onAir = $derived(program ? isOnAir(program, now) : false);
	const past = $derived(program ? Date.parse(program.end) <= now : false);
	const tags = $derived(
		program
			? [
					program.isMovie && t.livetv.movie,
					program.isSports && t.livetv.sports,
					program.isNews && t.livetv.news,
					program.isKids && t.livetv.kids
				].filter(Boolean)
			: []
	);

	async function run(fn: () => Promise<Program | null>): Promise<void> {
		if (!program) return;
		busy = true;
		failed = false;
		try {
			const updated = await fn();
			if (updated) {
				program = { ...program, ...updated };
				onchange?.(program);
			}
		} catch (e) {
			failed = true;
			// 0.44.0: Jellyfin ei voi kirjoittaa tallennuskansioon (palvelin hylkäsi ajastuksen).
			folder = e instanceof ApiError && e.data?.message === 'tallennuskansio';
		} finally {
			busy = false;
		}
	}

	// 1.11.0: oman kanavan ohjelma tarvitsee kanavan (sama opas voi olla usealla kanavalla).
	const record = () =>
		run(() => post<Program>('/api/livetv/timers', { programId: program!.id, ...(program!.own ? { channelId: program!.channelId } : {}) }));
	// 1.12.0: oman kanavan sarja = ytimen sääntö (kanava + ohjelman nimi).
	const recordSeries = () =>
		run(() => post<Program>('/api/livetv/series-timers', { programId: program!.id, ...(program!.own ? { channelId: program!.channelId } : {}) }));
	const cancel = () =>
		run(async () => {
			await del(`/api/livetv/timers/${program!.timerId}`);
			return { ...program!, timerId: null };
		});
	const cancelSeries = () =>
		run(async () => {
			await del(`/api/livetv/series-timers/${program!.seriesTimerId}`);
			return { ...program!, seriesTimerId: null, timerId: null };
		});

	function watch(): void {
		if (!program) return;
		dialog?.close();
		goto(`/tv/${program.channelId}`);
	}

	function onKey(e: KeyboardEvent): void {
		if (e.key === 'GoBack' || e.key === 'BrowserBack' || (e.key === 'Backspace' && !(e.target instanceof HTMLInputElement))) {
			e.preventDefault();
			dialog?.close();
		}
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog class="sheet" bind:this={dialog} aria-labelledby="ohjelma-otsikko" onkeydown={onKey}>
	{#if program}
		<header>
			<p class="when">
				<span class="ch">{channelName}</span>
				<span>{timeOfDay(program.start)}–{timeOfDay(program.end)}</span>
				{#if onAir}<span class="onair">{t.livetv.onAir}</span>{/if}
				{#if program.timerId}<span class="rec"><Icon name="record" size="0.8em" />{onAir ? t.livetv.recordingNow : t.livetv.recordingScheduled}</span>{/if}
			</p>
			<button class="icon" type="button" onclick={() => dialog?.close()} aria-label={t.player.cancel}>
				<Icon name="close" size="1.2em" />
			</button>
		</header>
		<h2 id="ohjelma-otsikko" class="title-font">{program.name}</h2>
		{#if program.episodeTitle || program.episodeNumber != null}
			<p class="ep">{[t.livetv.episode(program.seasonNumber, program.episodeNumber), program.episodeTitle].filter(Boolean).join(' · ')}</p>
		{/if}
		{#if tags.length}
			<p class="tags">{#each tags as tag (tag)}<span>{tag}</span>{/each}</p>
		{/if}
		{#if program.overview}<p class="overview">{program.overview}</p>{/if}

		<div class="actions">
			{#if onAir}
				<button class="btn primary" type="button" onclick={watch} data-autofocus><Icon name="play" />{t.livetv.watchLive}</button>
				<CastButton variant="button" live body={() => ({ channelId: program!.channelId })} onstarted={() => dialog?.close()} />
			{/if}
			{#if livetv.canManage && !past && (!program.own || program.recordable)}
				{#if program.timerId}
					<button class="btn" type="button" onclick={cancel} disabled={busy}>{t.livetv.cancelRecording}</button>
				{:else}
					<button class="btn" type="button" onclick={record} disabled={busy} data-autofocus={!onAir || undefined}>
						<Icon name="record" />{t.livetv.record}
					</button>
				{/if}
				{#if program.isSeries || program.own}
					{#if program.seriesTimerId}
						<button class="btn quiet" type="button" onclick={cancelSeries} disabled={busy}>{t.livetv.cancelSeries}</button>
					{:else}
						<button class="btn quiet" type="button" onclick={recordSeries} disabled={busy}><Icon name="series" />{t.livetv.recordSeries}</button>
					{/if}
				{/if}
			{/if}
		</div>
		{#if failed}<p class="notice error" role="alert">{folder ? t.livetv.recordFolder : t.app.offline}</p>{/if}
	{/if}
</dialog>

<style>
	.sheet {
		width: min(40rem, calc(100vw - 2rem));
		max-height: calc(100dvh - 3rem);
		padding: 1.3rem 1.5rem 1.5rem;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
		color: var(--snow);
		box-shadow: var(--shadow);
	}

	.sheet::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(3px);
	}

	header {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: 1rem;
	}

	.when {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.3rem 0.8rem;
		color: var(--frost);
		font-size: var(--fs-s);
		font-variant-numeric: tabular-nums;
	}

	.ch {
		color: var(--snow);
		font-weight: 600;
	}

	.onair {
		color: var(--sun);
		font-weight: 600;
	}

	.rec {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		color: var(--lingon);
		font-weight: 600;
	}

	h2 {
		margin-top: 0.5rem;
		font-size: var(--fs-2xl);
	}

	.ep {
		margin-top: 0.3rem;
		color: var(--frost);
	}

	.tags {
		display: flex;
		gap: 0.4rem;
		margin-top: 0.6rem;
	}

	.tags span {
		padding: 0.15rem 0.55rem;
		border-radius: 99px;
		border: 1px solid var(--line);
		font-size: var(--fs-xs);
		color: var(--frost);
	}

	.overview {
		margin-top: 0.9rem;
		max-width: 62ch;
		line-height: 1.6;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		margin-top: 1.3rem;
	}

	.icon {
		display: inline-grid;
		place-items: center;
		width: 2.6rem;
		height: 2.6rem;
		border: 0;
		border-radius: 50%;
		background: transparent;
		color: var(--snow);
		cursor: pointer;
		flex: none;
	}

	.icon:hover {
		background: color-mix(in oklab, var(--snow) 12%, transparent);
	}

	.notice {
		margin-top: 0.8rem;
	}
</style>
