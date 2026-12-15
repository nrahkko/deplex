<script lang="ts">
	// 0.39.0: "Tekoäly kertoo" nimikkeen sivulla: taustat tai vastaus yhteen kysymykseen (ei juonipaljastuksia).
	// Näkyy vain, kun palvelin ja profiili sallivat; pilvipalvelussa ensin profiilin hyväksyntä.
	import { ApiError, post } from '$lib/api';
	import { locale, t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import PilviSuostumus from './PilviSuostumus.svelte';

	let { itemId }: { itemId: string } = $props();

	const c = $derived(session.me?.aiChat);
	let auki = $state(false);
	let kysymys = $state('');
	let vastaus = $state('');
	let virhe = $state('');
	let kesken = $state(false);

	$effect(() => {
		void itemId;
		vastaus = virhe = kysymys = '';
		auki = false;
	});

	async function kysy(q?: string): Promise<void> {
		auki = true;
		if (!c?.consent) return;
		kesken = true;
		virhe = '';
		try {
			const r = await post<{ answer?: string; error?: string }>('/api/tekoaly/lisatieto', { itemId, kysymys: q || undefined, kieli: locale });
			vastaus = r.answer ?? '';
			if (r.error) virhe = `${t.kielimalli.error}: ${r.error}`;
		} catch (e) {
			virhe = e instanceof ApiError && typeof e.data?.message === 'string' ? `${t.kielimalli.error}: ${e.data.message}` : t.kielimalli.error;
		} finally {
			kesken = false;
		}
	}

	function laheta(ev: SubmitEvent): void {
		ev.preventDefault();
		if (kysymys.trim()) kysy(kysymys.trim());
	}
</script>

<section class="lisatieto" aria-label={t.kielimalli.infoTitle} data-tekoaly-lisatieto>
	{#if !auki}
		<button class="btn small" type="button" onclick={() => kysy()} data-lisatieto-avaa>✦ {t.kielimalli.infoButton}</button>
	{:else if !c?.consent}
		<PilviSuostumus oncancel={() => (auki = false)} />
	{:else}
		<h2 class="otsikko">✦ {t.kielimalli.infoTitle}</h2>
		<p class="muted small" data-lisatieto-minne>{c.cloud ? t.kielimalli.cloudTo(c.host ?? '') : t.kielimalli.localTo}</p>
		{#if kesken}<p class="muted" role="status">{t.kielimalli.thinking}</p>{/if}
		{#if vastaus && !kesken}
			<p class="vastaus" data-lisatieto-vastaus>{vastaus}</p>
			<p class="muted small">{t.kielimalli.answerNote}</p>
		{/if}
		{#if virhe}<p class="err small" role="alert" data-lisatieto-virhe>{virhe}</p>{/if}
		<form onsubmit={laheta}>
			<input class="input" type="text" bind:value={kysymys} maxlength="500" placeholder={t.kielimalli.askPlaceholder} aria-label={t.kielimalli.askPlaceholder} data-lisatieto-kysymys />
			<button class="btn small" type="submit" disabled={kesken || !kysymys.trim()} data-lisatieto-kysy>{t.kielimalli.ask}</button>
		</form>
	{/if}
</section>

<style>
	.lisatieto {
		display: grid;
		gap: 0.5rem;
		margin: 0.8rem 0;
		max-width: 46rem;
		min-width: 0;
		justify-items: start;
	}

	.otsikko {
		font-size: var(--fs-l, 1.1rem);
		margin: 0;
	}

	p {
		margin: 0;
	}

	.vastaus {
		white-space: pre-line;
		line-height: 1.5;
	}

	form {
		display: flex;
		gap: 0.5rem;
		width: 100%;
		min-width: 0;
	}

	form input {
		flex: 1;
		min-width: 0;
	}

	.err {
		color: var(--lingon);
	}
</style>
