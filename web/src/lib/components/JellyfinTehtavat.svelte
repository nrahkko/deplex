<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// beta.33: Asetukset → Jellyfin, ajastetut tehtävät (päätös 2.11.: tila ja toiminnot).
	// beta.49: ajastus näkyviin; esikatselukuvien tehtävän voi käynnistää ja pysäyttää (koeajo, `controls`).

	type Tehtava = {
		key: string | null;
		name: string | null;
		category: string | null;
		state: string | null;
		progress: number | null;
		lastEnd: string | null;
		lastStatus: string | null;
		schedule: { time: string; maxHours: number | null } | null;
		controls?: boolean;
	};

	let tasks = $state<Tehtava[] | null>(null);
	// beta.49.2: tyhjä lista saa selityksen, kun Jellyfin ei ole vielä käynnissä.
	let engineReady = $state(true);
	let busy = $state(false);
	let viesti = $state<{ key: string; text: string } | null>(null);

	async function load(): Promise<void> {
		try {
			const r = await get<{ tasks: Tehtava[]; engineReady?: boolean }>('/api/admin/tehtavat');
			tasks = r.tasks;
			engineReady = r.engineReady !== false;
		} catch {
			tasks = [];
		}
	}

	onMount(() => {
		load();
		const timer = setInterval(() => {
			if (!engineReady || tasks?.some((x) => x.state === 'Running' || x.state === 'Cancelling')) load();
		}, 5000);
		return () => clearInterval(timer);
	});

	function when(iso: string): string {
		return new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' });
	}

	async function ohjaa(x: Tehtava, toiminto: 'kaynnista' | 'pysayta'): Promise<void> {
		if (!x.key || busy) return;
		busy = true;
		try {
			await post(`/api/admin/esikatselukuvat/${toiminto}`, {});
			viesti = { key: x.key, text: toiminto === 'kaynnista' ? t.tehtavat.started : t.tehtavat.stopped };
		} catch {
			viesti = { key: x.key, text: t.tehtavat.failed };
		} finally {
			busy = false;
		}
		// beta.49.1: Jellyfin käynnistää tehtävän viiveellä; kysytään tila muutaman kerran, jotta painike vaihtuu.
		for (let i = 0; i < 4; i++) {
			await load();
			if (tasks?.some((y) => y.key === x.key && (toiminto === 'kaynnista') === (y.state === 'Running'))) break;
			await new Promise((r) => setTimeout(r, 1500));
		}
	}
</script>

<section aria-labelledby="tehtavat" data-tehtavat>
	<h2 id="tehtavat">{t.tehtavat.title}</h2>
	{#if tasks === null}
		<p class="muted">{t.app.loading}</p>
	{:else if !engineReady}
		<p class="muted" data-ei-valmis>{t.tehtavat.notReady}</p>
	{:else}
		<ul>
			{#each tasks as x (x.key ?? x.name)}
				<li data-tehtava={x.key}>
					<span class="nimi">
						{x.name ?? x.key}<span class="muted small">{x.category ? ` · ${x.category}` : ''}</span>
						{#if x.schedule}<span class="muted small ajastus" data-ajastus>{t.tehtavat.schedule(x.schedule.time, x.schedule.maxHours)}</span>{/if}
					</span>
					<span class="tila">
						<span class="muted small">
							{#if x.state === 'Running'}{t.tehtavat.running(x.progress ?? 0)}{:else if x.lastEnd}{t.tehtavat.last(when(x.lastEnd), x.lastStatus ?? '–')}{:else}{t.tehtavat.never}{/if}
						</span>
						{#if x.controls}
							{#if x.state === 'Running'}
								<button class="pieni" type="button" disabled={busy} onclick={() => ohjaa(x, 'pysayta')} data-pysayta>{t.tehtavat.stop}</button>
							{:else if x.state !== 'Cancelling'}
								<button class="pieni" type="button" disabled={busy} onclick={() => ohjaa(x, 'kaynnista')} data-kaynnista>{t.tehtavat.runNow}</button>
							{/if}
						{/if}
					</span>
					{#if viesti && viesti.key === x.key}<p class="muted small viesti" role="status">{viesti.text}</p>{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 1rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.45rem;
	}

	li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 0.3rem 1rem;
		flex-wrap: wrap;
	}

	.nimi {
		display: grid;
		min-width: 0;
	}

	.tila {
		display: inline-flex;
		align-items: center;
		gap: 0.6rem;
		flex-wrap: wrap;
	}

	.viesti {
		flex-basis: 100%;
		margin: 0;
	}

	.pieni {
		padding: 0.25rem 0.75rem;
		border-radius: 999px;
		border: 1px solid var(--line);
		background: transparent;
		color: inherit;
		font: inherit;
		font-size: var(--fs-s);
		cursor: pointer;
	}

	.pieni:disabled {
		opacity: 0.5;
		cursor: default;
	}

	.small {
		font-size: var(--fs-s);
	}
</style>
