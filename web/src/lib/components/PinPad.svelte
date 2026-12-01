<script lang="ts">
	import { onMount } from 'svelte';
	import { t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	let {
		title,
		message = '',
		error = '',
		busy = false,
		minLength = 4,
		maxLength = 6,
		onsubmit,
		oncancel
	}: {
		title: string;
		message?: string;
		error?: string;
		busy?: boolean;
		minLength?: number;
		maxLength?: number;
		onsubmit: (pin: string) => void;
		oncancel?: () => void;
	} = $props();

	let pin = $state('');
	let pad: HTMLDivElement;

	export function clear() {
		pin = '';
	}

	function press(d: string) {
		if (busy || pin.length >= maxLength) return;
		pin += d;
	}

	function back() {
		if (!busy) pin = pin.slice(0, -1);
	}

	function submit() {
		if (pin.length >= minLength && !busy) {
			const value = pin;
			pin = '';
			onsubmit(value);
		}
	}

	function onkey(e: KeyboardEvent) {
		if (/^[0-9]$/.test(e.key)) {
			e.preventDefault();
			press(e.key);
		} else if (e.key === 'Backspace') {
			e.preventDefault();
			back();
		} else if (e.key === 'Enter' && pin.length >= minLength) {
			e.preventDefault();
			submit();
		} else if (e.key === 'Escape' && oncancel) {
			e.preventDefault();
			oncancel();
		}
	}

	onMount(() => {
		pad.querySelector<HTMLButtonElement>('button[data-d="5"]')?.focus();
	});

	const keys = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];
</script>

<!-- Näppäimistön numerot kuunnellaan koko ryhmästä (painikkeiden kohdistus kuplii tänne). -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="pinpad" bind:this={pad} onkeydown={onkey} role="group" aria-label={title} tabindex="-1">
	<h2 class="title-font">{title}</h2>
	{#if message}<p class="muted message">{message}</p>{/if}

	<div class="dots" aria-live="polite" aria-label={`${pin.length} / ${maxLength}`}>
		{#each Array(maxLength) as _, i (i)}
			<span class="dot" class:filled={i < pin.length} class:optional={i >= minLength}></span>
		{/each}
	</div>

	<p class="error" role="alert">{error}</p>

	<div class="keys">
		{#each keys as d (d)}
			<button type="button" class="key" data-d={d} aria-label={t.pin.digit(d)} onclick={() => press(d)} aria-disabled={busy}>{d}</button>
		{/each}
		<button type="button" class="key icon" aria-label={t.pin.backspace} onclick={back} aria-disabled={busy || !pin}>
			<Icon name="backspace" size="1.4em" />
		</button>
		<button type="button" class="key" data-d="0" aria-label={t.pin.digit('0')} onclick={() => press('0')} aria-disabled={busy}>0</button>
		<button type="button" class="key icon ok" aria-label={t.pin.confirm} onclick={submit} aria-disabled={busy || pin.length < minLength}>
			<Icon name="check" size="1.5em" />
		</button>
	</div>

	{#if oncancel}
		<button type="button" class="btn quiet cancel" onclick={oncancel}>{t.pin.cancel}</button>
	{/if}
</div>

<style>
	.pinpad {
		display: grid;
		justify-items: center;
		gap: 1rem;
		max-width: 22rem;
		margin: 0 auto;
		text-align: center;
	}

	h2 {
		font-size: var(--fs-2xl);
	}

	.message {
		max-width: 20rem;
	}

	.dots {
		display: flex;
		gap: 0.85rem;
		margin-top: 0.5rem;
	}

	.dot {
		width: 0.95rem;
		height: 0.95rem;
		border-radius: 50%;
		border: 2px solid var(--frost);
		transition: background 0.12s var(--ease), border-color 0.12s var(--ease);
	}

	.dot.optional {
		border-style: dashed;
		opacity: 0.55;
	}

	.dot.filled {
		background: var(--sun);
		border-color: var(--sun);
		opacity: 1;
	}

	.error {
		min-height: 1.5em;
		color: var(--lingon);
		font-size: var(--fs-s);
	}

	.keys {
		display: grid;
		grid-template-columns: repeat(3, 4.6rem);
		gap: 0.9rem 1.2rem;
	}

	.key {
		width: 4.6rem;
		height: 4.6rem;
		border-radius: 50%;
		border: 1px solid var(--line);
		background: color-mix(in oklab, var(--night-2) 80%, transparent);
		font-size: var(--fs-xl);
		font-weight: 500;
		cursor: pointer;
		display: grid;
		place-items: center;
		transition: background 0.12s var(--ease), transform 0.1s var(--ease);
	}

	.key:hover:not([aria-disabled='true']) {
		background: var(--night-3);
	}

	.key:active:not([aria-disabled='true']) {
		transform: scale(0.95);
	}

	.key:focus-visible {
		border-radius: 50%;
	}

	.key.ok:not([aria-disabled='true']) {
		background: var(--sun);
		border-color: var(--sun);
		color: var(--sun-ink);
	}

	.key[aria-disabled='true'] {
		opacity: 0.4;
		cursor: default;
	}

	.cancel {
		margin-top: 0.25rem;
	}
</style>
