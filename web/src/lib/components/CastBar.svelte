<script lang="ts">
	import { session } from '$lib/session.svelte';
	import { goto } from '$app/navigation';
	import { cast } from '$lib/cast.svelte';
	import { clock, language } from '$lib/format';
	import type { CastTrack } from '$lib/types';
	import { t } from '$lib/i18n';
	import { music } from '$lib/music.svelte';
	import { radiopaja } from '$lib/radiopaja.svelte';
	import Icon from './Icon.svelte';

	// Kaukosäädin: televisiossa käynnissä oleva toisto. Ydin ohjaa televisiota, tämä
	// vain lähettää komennot. Yläreunan valoviiva on sama horisontti kuin muualla.

	let scrub = $state<number | null>(null);
	let leaving = $state(false);

	const dev = $derived(cast.active);
	const s = $derived(dev?.session ?? null);
	const live = $derived(s?.kind === 'live');
	const duration = $derived(s?.duration ?? 0);
	const shown = $derived(scrub ?? cast.position);
	const p = $derived(!live && duration > 0 ? Math.min(1, shown / duration) : live ? 1 : 0);
	const paused = $derived(s?.playerState === 'PAUSED');
	const buffering = $derived(s?.playerState === 'BUFFERING' || s?.playerState === 'IDLE');
	const volume = $derived(dev?.volume ?? 0.5);

	// 1.7: Media TV:n kaukosäädin: tekstityksen ja ääniraidan valinta (televisio aloittaa toiston samasta kohdasta).
	const tekstitykset = $derived(dev && cast.can('subtitle', dev) && dev.controls ? (s?.subtitles ?? []) : []);
	const aanet = $derived(dev && cast.can('audio', dev) && dev.controls ? (s?.audioTracks ?? []) : []);

	function raidanNimi(r: CastTrack, tekstitys: boolean): string {
		const nimi = language(r.language) ?? r.title ?? '–';
		if (tekstitys) return r.kind === 'burn' ? `${nimi}, ${t.player.burnIn}` : nimi;
		return r.kind === 'descriptive' ? `${nimi} – ${t.player.audioDescriptive}` : r.kind === 'commentary' ? `${nimi} – ${t.player.audioCommentary}` : nimi;
	}

	function seekBy(delta: number): void {
		cast.control('seek', Math.max(0, cast.position + delta));
	}

	async function resumeHere(): Promise<void> {
		if (!s) return;
		const item = s.itemId;
		leaving = true;
		await cast.control('stop');
		// Katselukohta tallentuu Jellyfiniin istunnon päättyessä; annetaan sille hetki.
		await new Promise((r) => setTimeout(r, 900));
		leaving = false;
		goto(`/katso/${item}`);
	}
</script>

{#if session.features.cast && dev && s}
	<section class="remote" class:raidat={tekstitykset.length > 0 || aanet.length > 1} aria-label={t.cast.playingOn(dev.name)} style:bottom={music.active || radiopaja.active ? 'calc(var(--player-h) + 1rem)' : '0'}>
		<div class="horizon" aria-hidden="true" style:--p={p} class:live></div>
		{#if !live && duration > 0 && cast.can('seek', dev)}
			<input
				class="line"
				type="range"
				min="0"
				max={Math.max(1, Math.floor(duration))}
				step="5"
				value={Math.floor(shown)}
				aria-label={t.player.seek}
				aria-valuetext={`${clock(shown)} / ${clock(duration)}`}
				oninput={(e) => (scrub = Number(e.currentTarget.value))}
				onchange={(e) => {
					cast.control('seek', Number(e.currentTarget.value));
					scrub = null;
				}}
			/>
		{/if}

		<div class="now">
			<span class="tv" aria-hidden="true"><Icon name="cast" size="1.4em" /></span>
			<span class="meta">
				<span class="where">{dev.name}{#if !s.mine} · {s.profileName}{/if}</span>
				<span class="title">{s.title}</span>
				<span class="sub">
					{#if buffering}{t.cast.buffering}{:else if paused}{t.cast.paused}{:else if live}{t.cast.live}{:else}{s.subtitle ?? ''}{/if}
				</span>
			</span>
		</div>

		<div class="controls">
			{#if !live && cast.can('seek', dev)}
				<button class="icon" type="button" onclick={() => seekBy(-10)} aria-label={t.player.rewind}><Icon name="rewind" size="1.3em" /></button>
			{/if}
			{#if cast.can('pause', dev)}
				<button
					class="icon play"
					type="button"
					onclick={() => cast.control(paused ? 'play' : 'pause')}
					aria-label={paused ? t.player.play : t.player.pause}
				>
					<Icon name={paused ? 'play' : 'pause'} size="1.35em" />
				</button>
			{/if}
			{#if !live && cast.can('seek', dev)}
				<button class="icon" type="button" onclick={() => seekBy(30)} aria-label={t.player.forward}><Icon name="forward" size="1.3em" /></button>
			{/if}
		</div>

		{#if !live && duration > 0}
			<p class="clock" aria-hidden="true">{clock(shown)} <span>/ {clock(duration)}</span></p>
		{/if}

		<div class="tools">
			{#if cast.can('volume', dev)}
				<button class="icon" type="button" onclick={() => cast.control('volume', Math.max(0, volume - 0.08))} aria-label={t.cast.volumeDown}>
					<span class="vol" aria-hidden="true">−</span>
				</button>
				<button class="icon" type="button" onclick={() => cast.control('mute', dev.muted ? 0 : 1)} aria-label={t.cast.mute} aria-pressed={!!dev.muted}>
					<Icon name={dev.muted ? 'volumeMute' : 'volume'} size="1.2em" />
				</button>
				<button class="icon" type="button" onclick={() => cast.control('volume', Math.min(1, volume + 0.08))} aria-label={t.cast.volumeUp}>
					<span class="vol" aria-hidden="true">+</span>
				</button>
			{/if}
			{#if tekstitykset.length}
				<label class="raita" data-cast-tekstitys>
					<Icon name="subtitles" size="1.2em" />
					<select
						aria-label={t.player.subtitles}
						value={String(s.subtitleIndex ?? -1)}
						onchange={(e) => cast.control('subtitle', Number(e.currentTarget.value))}
					>
						<option value="-1">{t.player.noSubtitles}</option>
						{#each tekstitykset as r (r.index)}<option value={String(r.index)}>{raidanNimi(r, true)}</option>{/each}
					</select>
				</label>
			{/if}
			{#if aanet.length > 1}
				<label class="raita" data-cast-aani>
					<Icon name="audio" size="1.2em" />
					<select aria-label={t.player.audio} value={String(s.audioIndex ?? '')} onchange={(e) => cast.control('audio', Number(e.currentTarget.value))}>
						{#each aanet as r (r.index)}<option value={String(r.index)}>{raidanNimi(r, false)}</option>{/each}
					</select>
				</label>
			{/if}
			{#if !live && s.mine}
				<button class="btn quiet here" type="button" onclick={resumeHere} disabled={leaving}>{t.cast.resumeHere}</button>
			{/if}
			<button class="btn quiet stop" type="button" onclick={() => cast.control('stop')}>{t.cast.stop}</button>
		</div>
	</section>
{/if}

<style>
	.remote {
		position: fixed;
		left: 0;
		right: 0;
		z-index: 16;
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto auto minmax(0, 1fr);
		align-items: center;
		gap: 1rem;
		min-height: var(--player-h);
		padding: 0.5rem var(--gutter) calc(0.5rem + env(safe-area-inset-bottom));
		background: color-mix(in oklab, var(--night-1) 94%, transparent);
		backdrop-filter: blur(14px);
		box-shadow: 0 -18px 40px -24px rgb(0 0 0 / 0.7);
	}

	:global([data-savy='vaalea']) .remote {
		box-shadow: 0 -1px 0 var(--line);
	}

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

	/* Suora lähetys: tasainen, hitaasti sykkivä viiva — ei kelattavaa aikajanaa. */
	.horizon.live {
		background: linear-gradient(90deg, transparent, var(--sun) 20%, var(--sun) 80%, transparent);
		animation: pulse 3.2s ease-in-out infinite;
	}

	@keyframes pulse {
		50% {
			opacity: 0.45;
		}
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

	.line::-webkit-slider-thumb {
		-webkit-appearance: none;
		width: 12px;
		height: 12px;
		margin-top: -5px;
		border-radius: 50%;
		background: var(--sun);
		opacity: 0;
	}

	.line:hover::-webkit-slider-thumb,
	.line:focus-visible::-webkit-slider-thumb {
		opacity: 1;
	}

	.line::-webkit-slider-runnable-track {
		height: 2px;
		background: transparent;
	}

	.now {
		display: flex;
		align-items: center;
		gap: 0.8rem;
		min-width: 0;
	}

	.tv {
		display: grid;
		place-items: center;
		width: 2.6rem;
		height: 2.6rem;
		border-radius: 8px;
		background: var(--sun-soft);
		color: var(--sun);
		flex: none;
	}

	.meta {
		display: grid;
		min-width: 0;
		line-height: 1.25;
	}

	.where {
		font-size: var(--fs-xs);
		color: var(--sun);
		letter-spacing: 0.02em;
	}

	.title {
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.sub {
		font-size: var(--fs-s);
		color: var(--frost);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.controls,
	.tools {
		display: flex;
		align-items: center;
		gap: 0.3rem;
	}

	.tools {
		justify-content: flex-end;
	}

	/* 1.7: raitavalinnat (Media TV). */
	.raita {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		color: var(--snow);
	}

	.raita select {
		width: 6.5rem;
		min-height: 2.4rem;
		padding: 0.2rem 0.4rem;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--night-2);
		color: inherit;
		font: inherit;
		font-size: var(--fs-s);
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
	}

	.icon:hover {
		background: color-mix(in oklab, var(--snow) 12%, transparent);
	}

	.icon.play {
		width: 3rem;
		height: 3rem;
		background: var(--snow);
		color: var(--night-0);
	}

	.vol {
		font-size: 1.4rem;
		line-height: 1;
	}

	.clock {
		font-variant-numeric: tabular-nums;
		font-size: var(--fs-s);
		color: var(--snow);
	}

	.clock span {
		color: var(--mist);
	}

	.btn.stop {
		color: var(--lingon);
	}

	.tools .btn {
		white-space: nowrap;
	}

	/* 1.7: raitavalinnat vievät kellon tilan kapeammalla ruudulla (aika on yhä liukusäätimen kuvauksessa). */
	@media (min-width: 52.01rem) and (max-width: 84rem) {
		.remote.raidat {
			grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
		}

		.remote.raidat .clock {
			display: none;
		}
	}

	@media (max-width: 52rem) {
		.tools {
			flex-wrap: wrap;
		}

		.remote {
			grid-template-columns: minmax(0, 1fr) auto;
			grid-template-areas: 'now controls' 'tools tools';
			row-gap: 0.4rem;
		}

		.now {
			grid-area: now;
		}

		.controls {
			grid-area: controls;
		}

		.tools {
			grid-area: tools;
			justify-content: space-between;
		}

		.clock {
			display: none;
		}
	}
</style>
