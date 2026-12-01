<script lang="ts">
	import { tick } from 'svelte';
	import { sized } from '$lib/api';
	import { clock } from '$lib/format';
	import { t } from '$lib/i18n';
	import { artistLine, music } from '$lib/music.svelte';
	import { moveFocus } from '$lib/spatial';
	import Icon from './Icon.svelte';
	import TrackList from './TrackList.svelte';

	// Pienoissoitin sivun alareunassa. Yläreunan valoviiva on kappaleen eteneminen:
	// sama horisontti kuin nostokuvan alla, ja sitä voi kelata.

	let dialog = $state<HTMLDialogElement>();
	let scrub = $state<number | null>(null);

	const cur = $derived(music.current);
	const shown = $derived(scrub ?? music.time);
	const p = $derived(music.duration > 0 ? Math.min(1, shown / music.duration) : 0);
	const b = $derived(music.duration > 0 ? Math.min(1, music.buffered / music.duration) : 0);
	const cover = $derived(sized(cur?.images.poster, 96));

	type Dir = 'ArrowUp' | 'ArrowDown' | 'ArrowLeft' | 'ArrowRight';

	/** Liukusäätimessä ylös ja alas siirtävät kohdistusta (kaukosäädin), sivuttain kelataan 10 s. */
	function onSeekKey(e: KeyboardEvent): void {
		if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
			e.preventDefault();
			moveFocus(e.key as Dir);
		} else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
			e.preventDefault();
			music.seek(music.time + (e.key === 'ArrowLeft' ? -10 : 10));
		}
	}

	function onVolumeKey(e: KeyboardEvent): void {
		if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
			e.preventDefault();
			moveFocus(e.key as Dir);
		}
	}

	async function openQueue(): Promise<void> {
		dialog?.showModal();
		await tick();
		dialog?.querySelector<HTMLButtonElement>('[aria-current="true"]')?.scrollIntoView({ block: 'center' });
		dialog?.querySelector<HTMLButtonElement>('[aria-current="true"]')?.focus();
	}

	function onDialogKey(e: KeyboardEvent): void {
		// Television takaisin-näppäin sulkee jonon kuten Escape.
		if (e.key === 'GoBack' || e.key === 'BrowserBack' || (e.key === 'Backspace' && !(e.target instanceof HTMLInputElement))) {
			e.preventDefault();
			dialog?.close();
		}
	}

	function stop(): void {
		dialog?.close();
		music.stop();
	}
</script>

{#if music.active && cur}
	<section class="mini" aria-label={t.music.nowPlaying}>
		<div class="horizon" aria-hidden="true" style:--p={p}></div>
		<input
			class="line"
			type="range"
			min="0"
			max={Math.max(1, Math.floor(music.duration))}
			step="1"
			value={Math.floor(shown)}
			style:--b={b}
			aria-label={t.player.seek}
			aria-valuetext={`${clock(shown)} / ${clock(music.duration)}`}
			oninput={(e) => (scrub = Number(e.currentTarget.value))}
			onchange={(e) => {
				music.seek(Number(e.currentTarget.value));
				scrub = null;
			}}
			onkeydown={onSeekKey}
		/>

		<a class="now" href={cur.albumId ? `/albumi/${cur.albumId}` : undefined}>
			<span class="cover">
				{#if cover}<img src={cover} alt="" />{:else}<Icon name="musiikki" size="1.3em" />{/if}
			</span>
			<span class="meta">
				<span class="title">{cur.name}</span>
				{#if music.phase === 'error'}
					<span class="sub error" role="status">{t.music.failed}</span>
				{:else}
					<span class="sub">{artistLine(cur)}</span>
				{/if}
			</span>
		</a>

		<div class="controls">
			<button class="icon prev" type="button" onclick={() => music.previous()} aria-label={t.music.previous}>
				<Icon name="skipPrev" size="1.25em" />
			</button>
			<button class="icon play" type="button" onclick={() => music.toggle()} aria-label={music.waiting && music.playing ? t.music.starting : music.playing ? t.music.pause : t.music.play}>
				{#if music.waiting && music.playing}
					<span class="spin" aria-hidden="true"></span>
				{:else}
					<Icon name={music.playing ? 'pause' : 'play'} size="1.35em" />
				{/if}
			</button>
			<button class="icon" type="button" onclick={() => music.next()} aria-label={t.music.next} disabled={!music.hasNext}>
				<Icon name="skipNext" size="1.25em" />
			</button>
		</div>

		<p class="clock" aria-hidden="true">{clock(shown)} <span>/ {clock(music.duration)}</span></p>

		<div class="tools">
			<div class="vol">
				<button class="icon" type="button" onclick={() => music.toggleMute()} aria-label={music.muted ? t.player.unmute : t.player.mute}>
					<Icon name={music.muted || music.volume === 0 ? 'volumeMute' : 'volume'} size="1.2em" />
				</button>
				<input
					type="range"
					min="0"
					max="1"
					step="0.05"
					value={music.muted ? 0 : music.volume}
					style:--p={music.muted ? 0 : music.volume}
					aria-label={t.player.volume}
					oninput={(e) => music.setVolume(Number(e.currentTarget.value))}
					onkeydown={onVolumeKey}
				/>
			</div>
			<button class="icon" type="button" onclick={openQueue} aria-label={t.music.openQueue} aria-haspopup="dialog">
				<Icon name="queue" size="1.25em" />
			</button>
			<button class="icon close" type="button" onclick={stop} aria-label={t.music.stop}>
				<Icon name="close" size="1.15em" />
			</button>
		</div>
	</section>

	<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
	<dialog class="queue" bind:this={dialog} aria-label={t.music.queue} onkeydown={onDialogKey}>
		<header>
			<h2>{t.music.queue}</h2>
			<p class="count">{t.music.trackCount(music.queue.length)}</p>
			<button class="icon" type="button" onclick={() => dialog?.close()} aria-label={t.music.closeQueue}>
				<Icon name="close" size="1.2em" />
			</button>
		</header>
		<div class="list">
			<TrackList tracks={music.queue} currentIndex={music.index} showCover onplay={(i) => music.jump(i)} />
		</div>
		<footer>
			<button class="btn danger" type="button" onclick={stop}>{t.music.stop}</button>
		</footer>
	</dialog>
{/if}

<style>
	.mini {
		position: fixed;
		left: 0;
		right: 0;
		bottom: 0;
		z-index: 15;
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
		align-items: center;
		gap: 1rem;
		min-height: var(--player-h);
		padding: 0.5rem var(--gutter) calc(0.5rem + env(safe-area-inset-bottom));
		background: color-mix(in oklab, var(--night-1) 92%, transparent);
		backdrop-filter: blur(14px);
		box-shadow: 0 -18px 40px -24px rgb(0 0 0 / 0.7);
	}

	:global([data-savy='vaalea']) .mini {
		box-shadow: 0 -1px 0 var(--line);
	}

	/* Valoviiva: soitettu osa hehkuu, kärki kirkkaimpana. */
	.horizon {
		position: absolute;
		left: 0;
		top: 0;
		height: 2px;
		width: calc(var(--p) * 100%);
		background: linear-gradient(90deg, transparent, var(--sun) 35%, color-mix(in oklab, var(--sun) 65%, white));
		box-shadow: 0 0 14px 1px var(--sun-soft);
		pointer-events: none;
	}

	.line {
		position: absolute;
		left: 0;
		right: 0;
		top: -0.6rem;
		width: 100%;
		height: 1.2rem;
		margin: 0;
		-webkit-appearance: none;
		appearance: none;
		background: transparent;
		cursor: pointer;
	}

	.line:focus-visible {
		outline: none;
	}

	.line::-webkit-slider-runnable-track {
		height: 2px;
		background: linear-gradient(90deg, transparent calc(var(--b) * 100%), var(--line) calc(var(--b) * 100%));
	}

	.line::-moz-range-track {
		height: 2px;
		background: linear-gradient(90deg, transparent calc(var(--b) * 100%), var(--line) calc(var(--b) * 100%));
	}

	.line::-webkit-slider-thumb {
		-webkit-appearance: none;
		width: 13px;
		height: 13px;
		margin-top: -5.5px;
		border-radius: 50%;
		border: 0;
		background: var(--sun);
		opacity: 0;
		transition: opacity 0.12s var(--ease);
	}

	.line::-moz-range-thumb {
		width: 13px;
		height: 13px;
		border-radius: 50%;
		border: 0;
		background: var(--sun);
		opacity: 0;
	}

	.line:hover::-webkit-slider-thumb,
	.line:focus-visible::-webkit-slider-thumb {
		opacity: 1;
		box-shadow: 0 0 0 6px var(--sun-soft);
	}

	.line:hover::-moz-range-thumb,
	.line:focus-visible::-moz-range-thumb {
		opacity: 1;
	}

	.now {
		display: flex;
		align-items: center;
		gap: 0.8rem;
		min-width: 0;
		border-radius: 8px;
	}

	.cover {
		display: grid;
		place-items: center;
		flex: none;
		width: 3.1rem;
		height: 3.1rem;
		border-radius: 5px;
		overflow: hidden;
		background: var(--night-2);
		color: var(--frost);
	}

	.cover img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.meta {
		display: grid;
		min-width: 0;
	}

	.title,
	.sub {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.title {
		font-weight: 600;
	}

	.sub {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.sub.error {
		color: var(--lingon);
	}

	.controls {
		display: flex;
		align-items: center;
		gap: 0.35rem;
	}

	.icon {
		display: grid;
		place-items: center;
		width: 2.6rem;
		height: 2.6rem;
		padding: 0;
		border: 0;
		border-radius: 50%;
		background: none;
		color: var(--frost);
		cursor: pointer;
	}

	.icon:hover:not(:disabled) {
		color: var(--snow);
		background: var(--night-2);
	}

	.icon:disabled {
		opacity: 0.35;
		cursor: default;
	}

	.icon.play {
		width: 3rem;
		height: 3rem;
		background: var(--snow);
		color: var(--night-0);
	}

	.icon.play:hover {
		background: var(--sun);
		color: var(--sun-ink);
	}

	.spin {
		width: 1.2rem;
		height: 1.2rem;
		border-radius: 50%;
		border: 2px solid color-mix(in oklab, var(--night-0) 30%, transparent);
		border-top-color: var(--night-0);
		animation: spin 0.8s linear infinite;
	}

	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}

	.clock {
		position: absolute;
		left: 50%;
		bottom: calc(0.15rem + env(safe-area-inset-bottom));
		transform: translateX(-50%);
		font-size: var(--fs-xs);
		color: var(--mist);
		font-variant-numeric: tabular-nums;
		display: none;
	}

	.tools {
		display: flex;
		align-items: center;
		justify-content: end;
		gap: 0.3rem;
	}

	.vol {
		display: none;
		align-items: center;
	}

	.vol input {
		width: 6.5rem;
		height: 1.6rem;
		margin: 0;
		-webkit-appearance: none;
		appearance: none;
		background: transparent;
		cursor: pointer;
	}

	.vol input:focus-visible {
		outline: none;
	}

	.vol input::-webkit-slider-runnable-track {
		height: 3px;
		border-radius: 2px;
		background: linear-gradient(90deg, var(--frost) calc(var(--p) * 100%), var(--line) calc(var(--p) * 100%));
	}

	.vol input::-moz-range-track {
		height: 3px;
		border-radius: 2px;
		background: linear-gradient(90deg, var(--frost) calc(var(--p) * 100%), var(--line) calc(var(--p) * 100%));
	}

	.vol input::-webkit-slider-thumb {
		-webkit-appearance: none;
		width: 12px;
		height: 12px;
		margin-top: -4.5px;
		border-radius: 50%;
		border: 0;
		background: var(--snow);
	}

	.vol input::-moz-range-thumb {
		width: 12px;
		height: 12px;
		border-radius: 50%;
		border: 0;
		background: var(--snow);
	}

	.vol input:focus-visible::-webkit-slider-thumb {
		box-shadow: 0 0 0 5px var(--sun-soft);
		background: var(--sun);
	}

	@media (hover: hover) and (min-width: 900px) {
		.vol {
			display: flex;
		}
	}

	@media (min-width: 720px) {
		.clock {
			display: block;
		}
		.mini {
			padding-bottom: calc(1.1rem + env(safe-area-inset-bottom));
		}
	}

	/* Puhelimessa: kansi ja nimi vasemmalla, toisto ja seuraava oikealla. */
	@media (max-width: 719px) {
		.mini {
			grid-template-columns: minmax(0, 1fr) auto auto;
			gap: 0.4rem;
		}
		.prev,
		.close {
			display: none;
		}
	}

	.queue {
		width: min(40rem, calc(100vw - 2rem));
		max-height: min(42rem, calc(100dvh - 3rem));
		padding: 0;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
		color: var(--snow);
		box-shadow: var(--shadow);
		overflow: hidden;
	}

	.queue[open] {
		display: grid;
		grid-template-rows: auto minmax(0, 1fr) auto;
	}

	.queue::backdrop {
		background: var(--scrim);
	}

	.queue header {
		display: flex;
		align-items: baseline;
		gap: 0.9rem;
		padding: 1.1rem 1.1rem 0.7rem 1.4rem;
		border-bottom: 1px solid var(--line);
	}

	.queue h2 {
		font-size: var(--fs-l);
	}

	.queue .count {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.queue header .icon {
		margin-left: auto;
		align-self: center;
	}

	.list {
		overflow-y: auto;
		padding: 0.5rem 0.4rem;
	}

	.queue footer {
		display: flex;
		justify-content: end;
		padding: 0.8rem 1.1rem 1.1rem;
		border-top: 1px solid var(--line);
	}

	@media (prefers-reduced-motion: reduce) {
		.spin {
			animation: none;
			border-top-color: color-mix(in oklab, var(--night-0) 30%, transparent);
		}
	}
</style>
