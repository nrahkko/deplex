<script lang="ts">
	// 0.39.0: "Mitä katsoisin?" hakusivulla. Profiili kertoo tuulensa, kielimalli valitsee enintään viisi nimikettä
	// profiilin omasta kirjastosta (palvelin hyväksyy vain kirjaston ehdokkaat) ja perustelee valinnan.
	import { ApiError, post } from '$lib/api';
	import { locale, t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { Item } from '$lib/types';
	import PilviSuostumus from './PilviSuostumus.svelte';
	import Poster from './Poster.svelte';

	type Vinkki = Item & { reason?: string };

	const c = $derived(session.me?.aiChat);
	let toive = $state('');
	let vinkit = $state<Vinkki[]>([]);
	let haettu = $state(false);
	let virhe = $state('');
	let kesken = $state(false);
	let suostumus = $state(false);

	async function ehdota(ev: SubmitEvent): Promise<void> {
		ev.preventDefault();
		if (!c?.consent) {
			suostumus = true;
			return;
		}
		kesken = true;
		virhe = '';
		try {
			const r = await post<{ items: Vinkki[]; error?: string }>('/api/tekoaly/vinkit', { toive: toive.trim() || undefined, kieli: locale });
			vinkit = r.items ?? [];
			if (r.error) virhe = `${t.kielimalli.error}: ${r.error}`;
			haettu = true;
		} catch (e) {
			virhe = e instanceof ApiError && typeof e.data?.message === 'string' ? `${t.kielimalli.error}: ${e.data.message}` : t.kielimalli.error;
		} finally {
			kesken = false;
		}
	}
</script>

<section class="vinkit" aria-labelledby="vinkit-otsikko" data-tekoaly-vinkit>
	<h2 id="vinkit-otsikko">✦ {t.kielimalli.tipsTitle}</h2>
	<p class="muted small">{t.kielimalli.tipsLead} {c?.cloud ? t.kielimalli.cloudTo(c.host ?? '') : t.kielimalli.localTo}</p>
	{#if suostumus && !c?.consent}
		<PilviSuostumus oncancel={() => (suostumus = false)} />
	{/if}
	<form onsubmit={ehdota}>
		<input class="input" type="text" bind:value={toive} maxlength="300" placeholder={t.kielimalli.tipsPlaceholder} aria-label={t.kielimalli.tipsTitle} data-vinkit-toive />
		<button class="btn" type="submit" disabled={kesken} data-vinkit-ehdota>{t.kielimalli.tipsButton}</button>
	</form>
	{#if kesken}<p class="muted" role="status">{t.kielimalli.thinking}</p>{/if}
	{#if virhe}<p class="err small" role="alert" data-vinkit-virhe>{virhe}</p>{/if}
	{#if !kesken && haettu && !vinkit.length && !virhe}<p class="muted">{t.kielimalli.tipsEmpty}</p>{/if}
	{#if vinkit.length && !kesken}
		<div class="grid">
			{#each vinkit as item (item.id)}
				<div class="vinkki" data-vinkki={item.id}>
					<Poster {item} fill width={260} />
					{#if item.reason}<p class="syy small">{item.reason}</p>{/if}
				</div>
			{/each}
		</div>
		<p class="muted small">{t.kielimalli.answerNote}</p>
	{/if}
</section>

<style>
	.vinkit {
		display: grid;
		gap: 0.6rem;
		margin: 1.2rem 0;
		min-width: 0;
	}

	h2 {
		margin: 0;
	}

	p {
		margin: 0;
	}

	form {
		display: flex;
		gap: 0.5rem;
		max-width: 40rem;
		min-width: 0;
	}

	form input {
		flex: 1;
		min-width: 0;
	}

	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
		gap: 2rem clamp(0.9rem, 1.6vw, 1.6rem);
		margin-top: 0.6rem;
	}

	.vinkki {
		display: grid;
		gap: 0.4rem;
		align-content: start;
		min-width: 0;
	}

	.syy {
		line-height: 1.4;
		overflow-wrap: anywhere;
	}

	.err {
		color: var(--lingon);
	}
</style>
