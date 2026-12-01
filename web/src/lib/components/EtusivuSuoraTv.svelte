<script lang="ts">
	import { get } from '$lib/api';
	import { t, timeOfDay } from '$lib/i18n';
	import { livetv, progressOf } from '$lib/livetv.svelte';
	import { session } from '$lib/session.svelte';
	import type { Channel } from '$lib/types';
	import ChannelMark from './ChannelMark.svelte';
	import Row from './Row.svelte';

	// beta.43 (päätös 7.11.2026): etusivun Suora TV -rivi. Näyttää profiilin valitsemat kanavat ja mitä
	// niillä on nyt menossa; kortti avaa kanavan. Kanavat haetaan samasta rajapinnasta kuin Suora TV
	// -sivulla, joten lupa, ikärajat ja yksityiset kanavat pätevät kuten siellä. Jos suora TV ei ole
	// käytössä tai yhtään valittua kanavaa ei löydy, rivi jää pois.
	let { channels: valitut }: { channels: string[] } = $props();

	let channels = $state<Channel[]>([]);
	let now = $state(Date.now());

	const profileId = $derived(session.me?.profile?.id);

	async function load(): Promise<void> {
		if (!profileId) return;
		await livetv.load(profileId);
		if (!livetv.enabled) {
			channels = [];
			return;
		}
		try {
			const r = await get<{ channels: Channel[]; serverTime: string }>('/api/livetv/channels');
			const byId = new Map(r.channels.map((c) => [c.id, c]));
			channels = valitut.map((id) => byId.get(id)).filter((c): c is Channel => !!c);
			now = Date.parse(r.serverTime) || Date.now();
		} catch {
			channels = [];
		}
	}

	$effect(() => {
		if (profileId) load();
	});

	$effect(() => {
		const id = setInterval(() => (now += 30_000), 30_000);
		return () => clearInterval(id);
	});
</script>

{#if channels.length}
	<div data-etusivu-suoratv>
		<Row title={t.etusivu.liveNow} href="/tv">
			{#each channels as c (c.id)}
				{@const p = progressOf(c.now, now)}
				<a class="chan" href={`/tv/${c.id}`} aria-label={`${c.name}, ${t.livetv.watch}`}>
					<ChannelMark name={c.name} number={c.number} image={c.image} size="m" />
					<span class="text">
						<span class="name">{c.name}</span>
						{#if c.now}
							<span class="prog title-font">{c.now.name}</span>
							<span class="time">{timeOfDay(c.now.start)}–{timeOfDay(c.now.end)}</span>
							<span class="track" aria-hidden="true"><span class="fill" style:--p={p}></span></span>
						{:else}
							<span class="prog muted">{t.livetv.nothing}</span>
						{/if}
					</span>
				</a>
			{/each}
		</Row>
	</div>
{/if}

<style>
	.chan {
		flex: none;
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 0.8rem;
		align-items: center;
		width: clamp(15rem, 22vw, 20rem);
		padding: 0.7rem 0.8rem;
		border-radius: 12px;
		background: var(--night-2);
		border: 1px solid var(--night-3);
		color: inherit;
		text-decoration: none;
		transition:
			transform 0.15s var(--ease),
			border-color 0.15s var(--ease);
	}

	.chan:hover,
	.chan:focus-visible {
		transform: translateY(-2px);
		border-color: var(--sun);
		outline: none;
	}

	.text {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.name {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.prog {
		font-size: var(--fs-m);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.time {
		font-size: var(--fs-xs);
		color: var(--frost);
	}

	.track {
		height: 3px;
		border-radius: 2px;
		background: var(--night-3);
		overflow: hidden;
	}

	.fill {
		display: block;
		height: 100%;
		width: calc(var(--p, 0) * 100%);
		background: var(--sun);
	}
</style>
