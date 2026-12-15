<script lang="ts">
	// 0.39.0: profiilin hyväksyntä pilvipalvelussa toimivalle kielimallille ennen ensimmäistä viestiä.
	import { get, put } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { Me } from '$lib/types';

	let { oncancel }: { oncancel?: () => void } = $props();
	let kesken = $state(false);
	let virhe = $state('');

	async function hyvaksy(): Promise<void> {
		kesken = true;
		virhe = '';
		try {
			await put('/api/me/kielimalli', { pilviHyvaksytty: true });
			session.set(await get<Me>('/api/me'));
		} catch {
			virhe = t.kielimalli.error;
		} finally {
			kesken = false;
		}
	}
</script>

<div class="suostumus" role="alertdialog" aria-labelledby="pilvi-otsikko" data-pilvi-suostumus>
	<p id="pilvi-otsikko"><strong>{t.kielimalli.consentTitle}</strong></p>
	<p class="small">{t.kielimalli.consentBody(session.me?.aiChat?.host ?? '')}</p>
	{#if virhe}<p class="small err" role="alert">{virhe}</p>{/if}
	<div class="napit">
		<button class="btn primary small" type="button" disabled={kesken} onclick={hyvaksy} data-pilvi-hyvaksy>{t.kielimalli.consentOk}</button>
		{#if oncancel}<button class="btn small" type="button" onclick={oncancel}>{t.kielimalli.cancel}</button>{/if}
	</div>
</div>

<style>
	.suostumus {
		padding: 0.8rem 1rem;
		border: 1px solid var(--lingon);
		border-radius: 12px;
		display: grid;
		gap: 0.5rem;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	p {
		margin: 0;
	}

	.napit {
		display: flex;
		gap: 0.5rem;
		flex-wrap: wrap;
	}

	.err {
		color: var(--lingon);
	}
</style>
