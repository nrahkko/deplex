<script lang="ts">
	import { ApiError, post } from '$lib/api';
	import { t } from '$lib/i18n';
	import { login, session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';
	import PinPad from './PinPad.svelte';

	// Pääprofiilin PIN-koodin asetus: ensimmäinen kirjautuminen tai unohtunut PIN.
	let { reset = false, ondone }: { reset?: boolean; ondone?: () => void } = $props();

	let first = $state<string | null>(null);
	let error = $state('');
	let busy = $state(false);
	let needReauth = $state(false);

	async function submit(pin: string) {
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
		try {
			const ownerId = session.me?.ownerId;
			const me = await post<Me>(`/api/profiles/${ownerId}/pin`, { pin });
			session.set(me);
			ondone?.();
		} catch (e) {
			first = null;
			if (e instanceof ApiError && e.code === 'reauth_required') {
				needReauth = true;
			} else {
				error = t.player.failed;
			}
		} finally {
			busy = false;
		}
	}
</script>

<main class="setpin">
	{#if needReauth}
		<div class="reauth">
			<p>{t.pin.reauth}</p>
			<button class="btn primary" type="button" onclick={() => login('/?pinreset=1', true)}>{t.pin.reauthButton}</button>
		</div>
	{:else}
		{#key first === null}
			<PinPad
				title={first === null ? (reset ? t.pin.resetTitle : t.pin.setTitle) : t.pin.again}
				message={first === null ? (reset ? t.pin.resetBody : t.pin.setBody) : ''}
				{error}
				{busy}
				onsubmit={submit}
			/>
		{/key}
	{/if}
</main>

<style>
	.setpin {
		min-height: 100vh;
		min-height: 100dvh;
		display: grid;
		place-items: center;
		padding: 2rem var(--gutter);
		background: radial-gradient(60% 40% at 50% 100%, var(--sun-soft), transparent 70%);
	}

	.reauth {
		display: grid;
		gap: 1rem;
		justify-items: center;
		text-align: center;
		max-width: 24rem;
	}
</style>
