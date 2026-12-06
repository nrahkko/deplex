<script lang="ts">
	import { clock } from '$lib/format';
	import { t } from '$lib/i18n';
	import { radiopaja } from '$lib/radiopaja.svelte';
	import Icon from './Icon.svelte';

	const p = $derived(radiopaja.duration > 0 ? Math.min(1, radiopaja.time / radiopaja.duration) : 0);
</script>

{#if radiopaja.active}
	<section class="radiobar" aria-label={t.radiopaja.playerLabel} data-radiobar={radiopaja.kind} data-radio-phase={radiopaja.phase}>
		{#if radiopaja.kind === 'podcast'}
			<div class="horizon" style:--p={p}></div>
			<input
				class="line"
				type="range"
				min="0"
				max={Math.max(1, radiopaja.duration)}
				step="1"
				value={radiopaja.time}
				aria-label={clock(radiopaja.time)}
				oninput={(e) => radiopaja.seek(Number(e.currentTarget.value))}
			/>
		{/if}
		<a class="now" href={radiopaja.kind === 'live' ? '/radiopaja?osio=live' : '/radiopaja?osio=podcastit'}>
			<div class="cover">
				{#if radiopaja.cover}<img src={radiopaja.cover} alt="" onerror={(e) => ((e.currentTarget as HTMLImageElement).style.visibility = 'hidden')} />{:else}<Icon name={radiopaja.kind === 'live' ? 'live' : 'audio'} size="1.3em" />{/if}
			</div>
			<div class="text">
				<span class="title">{radiopaja.title}</span>
				<span class="sub">
					{#if radiopaja.kind === 'live'}<span class="badge">{t.radiopaja.live}</span>{/if}
					{radiopaja.subtitle}
				</span>
			</div>
		</a>
		<div class="controls">
			{#if radiopaja.kind === 'podcast'}
				<button type="button" class="icon-btn" aria-label={t.radiopaja.back15} onclick={() => radiopaja.skip(-15)}><Icon name="rewind" size="1.2em" /></button>
			{/if}
			<button
				type="button"
				class="icon-btn play"
				aria-label={radiopaja.playing ? t.radiopaja.pause : t.radiopaja.play}
				onclick={() => radiopaja.toggle()}
				data-radio-toggle
			>
				<Icon name={radiopaja.playing ? 'pause' : 'play'} size="1.35em" />
			</button>
			{#if radiopaja.kind === 'podcast'}
				<button type="button" class="icon-btn" aria-label={t.radiopaja.forward30} onclick={() => radiopaja.skip(30)}><Icon name="forward" size="1.2em" /></button>
			{/if}
		</div>
		<div class="end">
			{#if radiopaja.kind === 'podcast'}
				<span class="time">{clock(radiopaja.time)} / {clock(radiopaja.duration)}</span>
			{:else if radiopaja.phase === 'error'}
				<span class="time err" data-radio-error>{t.radiopaja.playError}</span>
			{/if}
			<button type="button" class="icon-btn" aria-label={t.radiopaja.close} onclick={() => radiopaja.stop()} data-radio-close><Icon name="close" size="1.15em" /></button>
		</div>
	</section>
{/if}

<style>
	.icon-btn {
		display: grid;
		place-items: center;
		flex: none;
		width: 2.6rem;
		height: 2.6rem;
		padding: 0;
		border: 0;
		border-radius: 50%;
		background: none;
		color: var(--frost);
		cursor: pointer;
	}

	.icon-btn:hover:not(:disabled) {
		color: var(--snow);
		background: var(--night-2);
	}

	.icon-btn:disabled {
		opacity: 0.35;
		cursor: default;
	}

	.icon-btn:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 2px;
	}

	.icon-btn.play {
		width: 3rem;
		height: 3rem;
		background: var(--snow);
		color: var(--night-0);
	}

	.icon-btn.play:hover:not(:disabled) {
		background: var(--sun);
		color: var(--sun-ink);
	}

	.radiobar {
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

	:global([data-savy='vaalea']) .radiobar {
		box-shadow: 0 -1px 0 var(--line);
	}

	.horizon {
		position: absolute;
		left: 0;
		top: 0;
		height: 2px;
		width: calc(var(--p) * 100%);
		background: linear-gradient(90deg, transparent, var(--sun) 35%, color-mix(in oklab, var(--sun) 65%, white));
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
		opacity: 0;
		cursor: pointer;
	}

	.now {
		display: flex;
		align-items: center;
		gap: 0.8rem;
		min-width: 0;
		color: inherit;
		text-decoration: none;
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

	.text {
		display: grid;
		min-width: 0;
	}

	.title {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.sub {
		display: flex;
		gap: 0.4rem;
		align-items: center;
		font-size: var(--fs-s);
		color: var(--frost);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.badge {
		flex: none;
		padding: 0 0.35rem;
		border-radius: 4px;
		background: var(--lingon);
		color: white;
		font-size: 0.75em;
		font-weight: 700;
		text-transform: uppercase;
		letter-spacing: 0.04em;
	}

	.controls {
		display: flex;
		align-items: center;
		gap: 0.4rem;
	}

	.end {
		display: flex;
		justify-content: flex-end;
		align-items: center;
		gap: 0.6rem;
		min-width: 0;
	}

	.time {
		font-size: var(--fs-s);
		color: var(--frost);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}

	.time.err {
		color: var(--lingon);
		white-space: normal;
	}

	@media (max-width: 640px) {
		.radiobar {
			grid-template-columns: minmax(0, 1fr) auto auto;
			gap: 0.5rem;
		}

		.time {
			display: none;
		}
	}
</style>
