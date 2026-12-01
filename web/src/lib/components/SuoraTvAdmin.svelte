<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// beta.33 (päätös 2.11.2026): Asetukset → Suora TV ja tallenteet, palvelimen osa (pääprofiili, ylläpitäjä).
	// Päätös 2.11.: tila ja toiminnot, ei asetusten muokkausta (ne ovat compose-tiedostossa).

	type Task = { state: string | null; progress: number | null; lastEnd: string | null; lastStatus: string | null } | null;
	type Tila = {
		enabled: boolean;
		engineReady: boolean;
		tuners: { name: string; kind: string; count: number }[];
		services: { name: string | null; status: string | null; message: string | null }[];
		guide: { configured: boolean; task: Task };
		recordings: { configured: boolean; count: number | null; timers: number | null; seriesTimers: number | null };
		fallback: { channel: string; backup: string }[];
		passthroughHosts: string[];
		ownChannels: {
			enabled: boolean;
			accounts?: number;
			channels?: number;
			private?: number;
			notWorking?: number;
			pendingServers?: number;
			approvedServers?: number;
		};
	};

	let { onnotice }: { onnotice: (text: string) => void } = $props();

	let data = $state<Tila | null>(null);
	let failed = $state(false);
	let busy = $state(false);

	async function load(): Promise<void> {
		try {
			data = await get<Tila>('/api/admin/livetv');
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
		// Oppaan päivitys näkyy etenemisenä.
		const timer = setInterval(() => {
			if (data?.guide.task?.state === 'Running') load();
		}, 5000);
		return () => clearInterval(timer);
	});

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	async function refreshGuide(): Promise<void> {
		busy = true;
		try {
			await post('/api/admin/livetv/opas');
			onnotice(t.suoratvAsetukset.guideStarted);
			setTimeout(load, 1200);
		} catch {
			onnotice(t.app.offline);
		} finally {
			busy = false;
		}
	}
</script>

<section aria-labelledby="suoratv-palvelin" data-suoratv-admin>
	<h2 id="suoratv-palvelin">{t.suoratvAsetukset.server}</h2>
	<p class="muted small">{t.suoratvAsetukset.note}</p>
	{#if failed}
		<p class="notice error">{t.app.offline}</p>
	{:else if !data}
		<p class="muted">{t.app.loading}</p>
	{:else}
		{#if !data.engineReady}<p class="notice">{t.suoratvAsetukset.engineDown}</p>{/if}
		<dl class="facts">
			<div data-virittimet>
				<dt>{t.suoratvAsetukset.tuners}</dt>
				<dd>
					{#each data.tuners as tu (tu.name)}
						<span class="line">{tu.name} · {tu.kind} · {t.suoratvAsetukset.simultaneous(tu.count)}</span>
					{:else}{t.suoratvAsetukset.notConfigured}{/each}
				</dd>
			</div>
			{#if data.services.length}
				<div>
					<dt>{t.suoratvAsetukset.services}</dt>
					<dd>
						{#each data.services as s, i (i)}
							<span class="line">{s.name ?? '–'} · {s.status ?? '–'}{s.message ? ` (${s.message})` : ''}</span>
						{/each}
					</dd>
				</div>
			{/if}
			<div data-opas>
				<dt>{t.suoratvAsetukset.guide}</dt>
				<dd>
					{#if !data.guide.configured}
						{t.suoratvAsetukset.notConfigured}
					{:else if data.guide.task?.state === 'Running'}
						{t.suoratvAsetukset.guideRunning(data.guide.task.progress ?? 0)}
					{:else if data.guide.task?.lastEnd}
						{t.suoratvAsetukset.guideLast(when(data.guide.task.lastEnd), data.guide.task.lastStatus ?? '–')}
					{:else}
						{t.suoratvAsetukset.guideNever}
					{/if}
				</dd>
			</div>
			<div data-tallenteet>
				<dt>{t.suoratvAsetukset.recordings}</dt>
				<dd>
					{#if !data.recordings.configured}
						{t.suoratvAsetukset.notConfigured}
					{:else}
						{t.suoratvAsetukset.recordingCounts(data.recordings.count ?? 0, data.recordings.timers ?? 0, data.recordings.seriesTimers ?? 0)}
					{/if}
				</dd>
			</div>
			{#if data.fallback.length}
				<div data-varakanavat>
					<dt>{t.suoratvAsetukset.fallback}</dt>
					<dd>
						<span class="line muted small">{t.suoratvAsetukset.fallbackHint}</span>
						{data.fallback.map((f) => t.suoratvAsetukset.fallbackLine(f.channel, f.backup)).join(' · ')}
					</dd>
				</div>
			{/if}
			{#if data.passthroughHosts.length}
				<div>
					<dt>{t.suoratvAsetukset.passthrough}</dt>
					<dd>{data.passthroughHosts.join(', ')}</dd>
				</div>
			{/if}
			{#if data.ownChannels.enabled}
				<div data-omat-tila>
					<dt>{t.livetv.ownChannels}</dt>
					<dd>
						<span class="line">{t.suoratvAsetukset.ownStats(data.ownChannels.accounts ?? 0, data.ownChannels.channels ?? 0, data.ownChannels.private ?? 0, data.ownChannels.notWorking ?? 0)}</span>
						{t.suoratvAsetukset.servers(data.ownChannels.approvedServers ?? 0, data.ownChannels.pendingServers ?? 0)}
					</dd>
				</div>
			{/if}
		</dl>
		{#if data.guide.configured}
			<button class="btn" type="button" onclick={refreshGuide} disabled={busy || !data.engineReady || data.guide.task?.state === 'Running'} data-opas-paivita>
				{t.suoratvAsetukset.guideRefresh}
			</button>
		{/if}
	{/if}
</section>

<style>
	section {
		display: grid;
		gap: 1.2rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	.facts {
		margin: 0;
		display: grid;
		gap: 0.7rem;
	}

	.facts div {
		display: flex;
		flex-wrap: wrap;
		gap: 0.2rem 1rem;
	}

	dt {
		color: var(--frost);
		min-width: 12rem;
	}

	dd {
		margin: 0;
	}

	.btn {
		justify-self: start;
	}

	.small {
		font-size: var(--fs-s);
	}

	.line {
		display: block;
	}
</style>
