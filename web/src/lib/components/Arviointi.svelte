<script lang="ts">
	import { put } from '$lib/api';
	import { t } from '$lib/i18n';
	import type { Arvo } from '$lib/types';
	import Icon from './Icon.svelte';

	// 1.4 (päätös 3.12.2026, suunnitelma 4.4): oma arvio elokuvalle tai sarjalle. Sama painike uudelleen poistaa
	// arvion. Arvio näkyy vain profiilille itselleen ja vaikuttaa vain sen omiin suosituksiin.
	let { itemId, arvo = $bindable(null) }: { itemId: string; arvo?: Arvo | null } = $props();

	let busy = $state(false);
	let virhe = $state(false);

	const VALINNAT: { arvo: Arvo; ikoni: string }[] = [
		{ arvo: -1, ikoni: 'peukkuAlas' },
		{ arvo: 1, ikoni: 'peukkuYlos' },
		{ arvo: 2, ikoni: 'peukkuKaksi' }
	];

	const nimi = (a: Arvo): string => (a === -1 ? t.arvio.alas : a === 1 ? t.arvio.ylos : t.arvio.rakastin);

	async function valitse(a: Arvo): Promise<void> {
		const uusi = arvo === a ? null : a;
		const vanha = arvo;
		arvo = uusi;
		busy = true;
		virhe = false;
		try {
			await put('/api/me/arvio', { itemId, arvo: uusi });
		} catch {
			arvo = vanha;
			virhe = true;
		} finally {
			busy = false;
		}
	}
</script>

<div class="arviointi" role="group" aria-label={t.arvio.otsikko} title={t.arvio.vihje} data-arviointi={arvo ?? ''}>
	{#each VALINNAT as v (v.arvo)}
		<button
			class="btn quiet peukku"
			type="button"
			disabled={busy}
			aria-pressed={arvo === v.arvo}
			aria-label={arvo === v.arvo ? `${nimi(v.arvo)} (${t.arvio.poista})` : nimi(v.arvo)}
			title={nimi(v.arvo)}
			onclick={() => valitse(v.arvo)}
			data-arvo={v.arvo}
		>
			<Icon name={v.ikoni} />
		</button>
	{/each}
</div>
{#if virhe}<p class="virhe" role="alert">{t.arvio.virhe}</p>{/if}

<style>
	.arviointi {
		display: inline-flex;
		gap: 0.25rem;
		align-items: center;
	}

	.peukku {
		padding-inline: 0.75rem;
	}

	.peukku[aria-pressed='true'] {
		color: var(--sun);
		border-color: var(--sun);
	}

	/* Yksittäinen peukku täyttyy valittuna; kahdessa peukussa etummainen on jo täytetty (takimmainen jää ääriviivaksi). */
	.peukku[aria-pressed='true']:not([data-arvo='2']) :global(svg path) {
		fill: currentColor;
	}

	.virhe {
		flex-basis: 100%;
		margin: 0;
		color: var(--danger, #ef6577);
		font-size: var(--fs-s);
	}
</style>
