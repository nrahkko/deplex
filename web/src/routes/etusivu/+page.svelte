<script lang="ts">
	// beta.59 (päätös 10.11.2026, vaihtoehto C): etusivun rivien muokkaus omana sivunaan (etusivun alareunasta ja
	// Asetukset → Profiili ja ulkoasu). Profiilikohtainen, kuten ennenkin.
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import EtusivuAsetukset from '$lib/components/EtusivuAsetukset.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let notice = $state('');
	let ajastin: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		if (!notice) return;
		clearTimeout(ajastin);
		ajastin = setTimeout(() => (notice = ''), 3500);
		return () => clearTimeout(ajastin);
	});
</script>

<svelte:head>
	<title>{t.asetukset.etusivuMuokkaa} – {session.appName}</title>
</svelte:head>

<div class="page muokkaus">
	<a class="takaisin" href="/"><Icon name="back" />{t.nav.home}</a>
	<h1 class="title-font">{t.asetukset.etusivuMuokkaa}</h1>
	{#if session.me?.profile}
		<EtusivuAsetukset onnotice={(text) => (notice = text)} />
	{/if}
</div>

<p class="toast" class:shown={!!notice} role="status" aria-live="polite">{notice}</p>

<style>
	.muokkaus {
		padding-top: 6.4rem;
		max-width: 48rem;
		display: grid;
		gap: 1.6rem;
	}

	h1 {
		font-size: var(--fs-2xl);
	}

	.takaisin {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		color: var(--frost);
		text-decoration: none;
		font-size: var(--fs-s);
	}

	.toast {
		position: fixed;
		left: 50%;
		bottom: 2rem;
		transform: translate(-50%, 1rem);
		padding: 0.7rem 1.1rem;
		border-radius: 10px;
		background: var(--night-3);
		color: var(--snow);
		opacity: 0;
		pointer-events: none;
		transition: opacity 0.2s var(--ease), transform 0.2s var(--ease);
	}

	.toast.shown {
		opacity: 1;
		transform: translate(-50%, 0);
	}
</style>
