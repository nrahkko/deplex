<script lang="ts">
	import { onMount } from 'svelte';
	import { t } from '$lib/i18n';
	import PinPad from './PinPad.svelte';

	// Uusi PIN-koodi kahteen kertaan. onsubmit palauttaa virheviestin tai null.
	let {
		title,
		onsubmit,
		onclose
	}: { title: string; onsubmit: (pin: string) => Promise<string | null>; onclose: () => void } = $props();

	let dialog = $state<HTMLDialogElement>();
	let first = $state<string | null>(null);
	let error = $state('');
	let busy = $state(false);

	onMount(() => dialog?.showModal());

	async function submit(pin: string): Promise<void> {
		if (first === null) {
			first = pin;
			error = '';
			return;
		}
		if (pin !== first) {
			first = null;
			error = t.pin.mismatch;
			return;
		}
		busy = true;
		const problem = await onsubmit(pin);
		busy = false;
		if (problem) {
			first = null;
			error = problem;
		} else {
			dialog?.close();
		}
	}
</script>

<dialog bind:this={dialog} onclose={onclose} aria-label={title}>
	{#key first === null}
		<PinPad title={first === null ? title : t.pin.again} {error} {busy} onsubmit={submit} oncancel={() => dialog?.close()} />
	{/key}
</dialog>

<style>
	dialog {
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 2rem 2.2rem 1.6rem;
		box-shadow: var(--shadow);
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}
</style>
