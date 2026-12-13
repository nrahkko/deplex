<script lang="ts">
	import type { Snippet } from 'svelte';

	// 1.18: pieni pudotusvalikko painikkeen alle (Lataa, Arvioi). Sulkeutuu Esc-näppäimellä ja napautuksella ulkopuolelle.
	let {
		nappi,
		children,
		auki = $bindable(false),
		luokka = 'btn quiet',
		nimi = undefined,
		otsikko = undefined,
		oikea = false,
		disabled = false,
		painettu = undefined,
		tunniste = ''
	}: {
		nappi: Snippet;
		children: Snippet;
		auki?: boolean;
		luokka?: string;
		nimi?: string;
		otsikko?: string;
		oikea?: boolean;
		disabled?: boolean;
		painettu?: boolean;
		tunniste?: string;
	} = $props();

	let juuri = $state<HTMLElement | null>(null);

	// Takaisin-näppäin sulkee valikon eikä vie sivulta pois: kaappausvaiheessa ennen sivun omaa takaisin-käsittelijää
	// (spatial.ts ohittaa tapahtuman, jonka oletus on estetty).
	$effect(() => {
		if (!auki) return;
		const f = (e: KeyboardEvent) => {
			if (e.key !== 'Escape' && e.key !== 'GoBack' && e.key !== 'BrowserBack') return;
			e.preventDefault();
			auki = false;
			juuri?.querySelector('button')?.focus();
		};
		window.addEventListener('keydown', f, true);
		return () => window.removeEventListener('keydown', f, true);
	});

	function ulkoa(e: MouseEvent): void {
		if (auki && juuri && !juuri.contains(e.target as Node)) auki = false;
	}
</script>

<svelte:window onclick={ulkoa} />

<span class="pudotus" bind:this={juuri} data-pudotus={tunniste} data-auki={auki}>
	<button
		class={luokka}
		type="button"
		aria-haspopup="true"
		aria-expanded={auki}
		aria-label={nimi}
		aria-pressed={painettu}
		title={otsikko}
		{disabled}
		onclick={() => (auki = !auki)}
		data-pudotus-nappi={tunniste}
	>
		{@render nappi()}
	</button>
	{#if auki}
		<div class="paneeli" class:oikea role="group" aria-label={nimi ?? otsikko}>
			{@render children()}
		</div>
	{/if}
</span>

<style>
	.pudotus {
		position: relative;
		display: inline-flex;
	}

	.paneeli {
		position: absolute;
		z-index: 30;
		top: calc(100% + 0.4rem);
		left: 0;
		display: grid;
		gap: 0.25rem;
		min-width: 15rem;
		max-width: min(22rem, 88vw);
		padding: 0.4rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--night-2);
		box-shadow: var(--shadow);
		text-align: left;
	}

	.paneeli.oikea {
		left: auto;
		right: 0;
	}
</style>
