<script lang="ts">
	import { tick } from 'svelte';
	import { cast } from '$lib/cast.svelte';
	import { session } from '$lib/session.svelte';
	import { t } from '$lib/i18n';
	import type { CastDeviceStatus } from '$lib/types';
	import Icon from './Icon.svelte';

	// "Toista telkkarissa": valitaan televisio, tarkistetaan sen tila ja pyydetään ydintä
	// aloittamaan toisto. Toisto alkaa televisiossa, ei tässä selaimessa.

	let {
		body,
		onbefore,
		onstarted,
		variant = 'icon',
		live = false,
		remote
	}: {
		/** Toistopyyntö lasketaan vasta painettaessa (esim. nykyinen toistokohta). */
		body: () => Record<string, unknown>;
		/** Ennen toiston aloitusta (esim. oman toiston tallennus ja pysäytys). */
		onbefore?: () => void | Promise<void>;
		onstarted?: () => void;
		variant?: 'icon' | 'button';
		/** Kanava: Media-televisiot eivät vielä toista suoraa TV:tä (beta.23, vaihe 1). */
		live?: boolean;
		/** beta.38: selaimen oma etätoisto (Remote Playback API: Chromecast, Google Cast -televisio,
		 *  AirPlay). Selain etsii laitteet itse; ydin ei näe eikä listaa niitä. Palauttaa true, kun
		 *  laite valittiin, 'cancel', kun käyttäjä perui, ja false, kun lähetys ei onnistu. */
		remote?: () => Promise<boolean | 'cancel'>;
	} = $props();

	const shown = $derived(cast.devices.filter((d) => !(live && d.kind === 'mediatv')));

	let dialog = $state<HTMLDialogElement>();
	let phase = $state<'checking' | 'ready' | 'starting' | 'failed'>('checking');
	let starting = $state<string | null>(null);
	let remoteFailed = $state(false);

	function note(d: CastDeviceStatus): string | null {
		if (!d.reachable || d.error) return t.cast.unreachable;
		if (d.session && !d.session.mine) return t.cast.inUse(d.session.profileName);
		if (d.app && !d.app.ours && d.app.name) return t.cast.busy(d.app.name);
		return null;
	}

	async function open(): Promise<void> {
		phase = 'checking';
		remoteFailed = false;
		dialog?.showModal();
		if (cast.configured) await cast.refresh(true);
		phase = 'ready';
		await tick();
		dialog?.querySelector<HTMLButtonElement>('button.primary:not([disabled])')?.focus();
	}

	async function start(d: CastDeviceStatus): Promise<void> {
		starting = d.id;
		phase = 'starting';
		const req = body();
		await onbefore?.();
		const ok = await cast.play(d.id, req);
		starting = null;
		if (ok) {
			dialog?.close();
			onstarted?.();
		} else {
			phase = 'failed';
		}
	}

	/** Selaimen laitevalikko avautuu sivun päälle; ikkuna jää odottamaan tulosta. */
	async function startRemote(): Promise<void> {
		if (!remote) return;
		remoteFailed = false;
		starting = 'remote';
		phase = 'starting';
		const r = await remote();
		starting = null;
		if (r === true) {
			dialog?.close();
		} else {
			phase = 'ready';
			remoteFailed = r === false;
		}
	}

	function onKey(e: KeyboardEvent): void {
		if (e.key === 'GoBack' || e.key === 'BrowserBack' || (e.key === 'Backspace' && !(e.target instanceof HTMLInputElement))) {
			e.preventDefault();
			dialog?.close();
		}
	}
</script>

{#if session.features.cast && (cast.configured || remote)}
	{#if variant === 'icon'}
		<button class="icon" type="button" onclick={open} aria-label={t.cast.toTv} aria-haspopup="dialog">
			<Icon name="cast" size="1.5em" />
		</button>
	{:else}
		<button class="btn" type="button" onclick={open} aria-haspopup="dialog">
			<Icon name="cast" />{t.cast.button}
		</button>
	{/if}
{/if}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog class="picker" bind:this={dialog} aria-labelledby="cast-otsikko" onkeydown={onKey}>
	<header>
		<h2 id="cast-otsikko">{t.cast.toTv}</h2>
		<button class="icon" type="button" onclick={() => dialog?.close()} aria-label={t.player.cancel}>
			<Icon name="close" size="1.2em" />
		</button>
	</header>
	{#if phase === 'checking'}
		<p class="status" role="status"><span class="spin" aria-hidden="true"></span>{t.cast.checking}</p>
	{:else}
		<ul>
			{#each shown as d (d.id)}
				{@const warn = note(d)}
				<li>
					<span class="tv" aria-hidden="true"><Icon name="cast" size="1.6em" /></span>
					<span class="what">
						<span class="name">{d.name}</span>
						{#if starting === d.id}
							<span class="sub" role="status" data-odottaa
								><span class="spin" aria-hidden="true"></span>{d.kind === 'mediatv' ? t.cast.startingTv : t.cast.starting}</span
							>
						{:else if warn}
							<span class="sub">{warn}</span>
						{:else if d.kind === 'mediatv'}
							<span class="sub" data-mediatv>{t.cast.mediaTv}</span>
						{/if}
					</span>
					<button class="btn primary" type="button" onclick={() => start(d)} disabled={phase === 'starting' || !d.reachable}>
						{t.cast.start}
					</button>
				</li>
			{/each}
			{#if remote}
				<li data-remote>
					<span class="tv" aria-hidden="true"><Icon name="cast" size="1.6em" /></span>
					<span class="what">
						<span class="name">{t.cast.remoteName}</span>
						{#if starting === 'remote'}
							<span class="sub" role="status"><span class="spin" aria-hidden="true"></span>{t.cast.remoteChoosing}</span>
						{:else}
							<span class="sub">{t.cast.remoteSub}</span>
						{/if}
					</span>
					<button class="btn primary" type="button" onclick={startRemote} disabled={phase === 'starting'}>
						{t.cast.remoteChoose}
					</button>
				</li>
			{/if}
		</ul>
		{#if remoteFailed}
			<p class="notice error" role="alert" data-remote-failed>{t.cast.remoteFailed}</p>
		{/if}
		{#if cast.tvHint && !live}
			<p class="hint" data-tv-hint>{shown.some((d) => d.kind === 'mediatv') ? t.cast.tvHint : t.cast.tvHintEmpty}</p>
		{/if}
		{#if phase === 'failed'}
			<p class="notice error" role="alert" data-cast-virhe={cast.error}>
				{cast.error === 'declined'
					? t.cast.declined
					: cast.error === 'noAnswer'
						? t.cast.noAnswer
						: cast.error === 'pendingOther'
							? t.cast.pendingOther
							: t.cast.failed}
			</p>
		{/if}
	{/if}
</dialog>

<style>
	.icon {
		display: inline-grid;
		place-items: center;
		width: 2.8rem;
		height: 2.8rem;
		border: 0;
		border-radius: 50%;
		background: transparent;
		color: var(--snow);
		cursor: pointer;
	}

	.icon:hover {
		background: color-mix(in oklab, var(--snow) 12%, transparent);
	}

	.picker {
		/* beta.23.1: soittimessa ikkuna on ohjainten sisällä, ja piiloutuneet ohjaimet (pointer-events:
		   none) estivät kosketukset: rasti ei toiminut puhelimessa. Ikkuna ottaa kosketukset aina vastaan. */
		pointer-events: auto;
		width: min(34rem, calc(100vw - 2rem));
		padding: 1.2rem 1.4rem 1.4rem;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--night-1);
		color: var(--snow);
		box-shadow: var(--shadow);
	}

	.picker::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(3px);
	}

	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		margin-bottom: 0.8rem;
	}

	h2 {
		font-size: var(--fs-l);
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.6rem;
	}

	li {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr) auto;
		align-items: center;
		gap: 0.9rem;
		padding: 0.8rem 0.9rem;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--night-2);
	}

	.tv {
		color: var(--sun);
	}

	.what {
		display: grid;
		gap: 0.15rem;
	}

	.name {
		font-weight: 600;
	}

	.sub,
	.status {
		display: flex;
		align-items: center;
		gap: 0.5rem;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.status {
		padding: 1rem 0;
	}

	.notice {
		margin-top: 0.8rem;
	}

	.hint {
		margin-top: 0.8rem;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.spin {
		width: 0.95em;
		height: 0.95em;
		border-radius: 50%;
		border: 2px solid var(--line);
		border-top-color: var(--sun);
		animation: spin 0.9s linear infinite;
	}

	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}

	@media (max-width: 30rem) {
		li {
			grid-template-columns: auto minmax(0, 1fr);
		}

		li .btn {
			grid-column: 1 / -1;
		}
	}
</style>
