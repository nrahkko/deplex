<script lang="ts">
	import { onMount } from 'svelte';
	import { ApiError, post } from '$lib/api';
	import { t, timeOfDay } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';
	import PinPad from './PinPad.svelte';

	// Aktiivisen profiilin PIN-koodin uusi vahvistus (esim. profiilien hallinta).
	let { message = '', ondone, oncancel }: { message?: string; ondone: () => void; oncancel: () => void } = $props();

	let dialog = $state<HTMLDialogElement>();
	let error = $state('');
	let busy = $state(false);
	let done = false;

	onMount(() => dialog?.showModal());

	async function submit(pin: string): Promise<void> {
		busy = true;
		error = '';
		try {
			const me = await post<Me>('/api/session/pin', { pin });
			session.set(me);
			done = true;
			dialog?.close();
			ondone();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'wrong_pin') error = t.pin.wrong(Number(e.data?.remaining ?? 0));
			else if (e instanceof ApiError && e.code === 'locked') error = t.pin.locked(timeOfDay(String(e.data?.until ?? '')));
			else error = t.app.offline;
		} finally {
			busy = false;
		}
	}

	function closed(): void {
		if (!done) oncancel();
	}
</script>

<dialog bind:this={dialog} onclose={closed} aria-label={t.pin.enter}>
	<PinPad title={t.pin.enter} {message} {error} {busy} onsubmit={submit} oncancel={() => dialog?.close()} />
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
