<script lang="ts">
	import { onMount } from 'svelte';
	import { get } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import type { Stats, StatsHistory } from '$lib/types';

	// Tilastot (beta.22, päätös 31.10.2026, ehdotus ee985ead): mitä katsottu, millä profiililla,
	// millä laitteella ja kuinka monesti. Vain ylläpitäjätilin pääprofiili, vain selaimessa.
	// IP-osoite näkyy vain lyhennettynä ja vain 90 vrk; sijaintia ei selvitetä.

	const PERIODS = ['7', '30', '365', 'kaikki'] as const;
	type Period = (typeof PERIODS)[number];

	let period = $state<Period>('30');
	let data = $state<Stats | null>(null);
	let failed = $state(false);
	let history = $state<StatsHistory | null>(null);
	let historyBusy = $state(false);
	let historyFailed = $state(false);

	async function load(): Promise<void> {
		try {
			data = await get<Stats>(`/api/admin/tilastot?jakso=${period}`);
			failed = false;
		} catch {
			failed = true;
		}
	}

	async function loadHistory(): Promise<void> {
		historyBusy = true;
		try {
			history = await get<StatsHistory>('/api/admin/tilastot/historia');
			historyFailed = false;
		} catch {
			historyFailed = true;
		} finally {
			historyBusy = false;
		}
	}

	onMount(() => {
		load();
	});

	function duration(s: number): string {
		const m = Math.round(s / 60);
		return t.stats.hours(Math.floor(m / 60), m % 60);
	}

	function when(iso: string | null | undefined): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	function day(iso: string | null | undefined): string {
		return iso ? new Date(iso).toLocaleDateString(dateLocale) : '–';
	}

	function who(profile: string, account: string): string {
		return profile === account ? profile : `${profile} (${account})`;
	}
</script>

<section aria-labelledby="tilastot" data-stats>
	<h2 id="tilastot">{t.stats.title}</h2>
	<p class="muted">{t.stats.intro}</p>

	<div class="filters" role="radiogroup" aria-label={t.stats.title}>
		{#each PERIODS as value (value)}
			<button
				type="button"
				class="chip"
				role="radio"
				aria-checked={period === value}
				data-stats-period={value}
				onclick={() => {
					period = value;
					load();
				}}>{t.stats.periods[value]}</button
			>
		{/each}
	</div>

	{#if failed}
		<p class="notice error">{t.stats.failed}</p>
	{:else if data}
		<dl class="cards" data-stats-summary>
			<div><dt>{t.stats.views}</dt><dd>{data.yhteenveto.kerrat}</dd></div>
			<div><dt>{t.stats.time}</dt><dd>{duration(data.yhteenveto.sekunnit)}</dd></div>
			<div><dt>{t.stats.titles}</dt><dd>{data.yhteenveto.kohteita}</dd></div>
			<div><dt>{t.stats.profilesActive}</dt><dd>{data.yhteenveto.profiileja}</dd></div>
		</dl>
		{#if data.yhteenveto.musiikki}<p class="muted small">{t.stats.music(data.yhteenveto.musiikki)}</p>{/if}

		{#if !data.katsotuimmat.length && !data.aikajana.length}
			<p class="muted">{t.stats.none}</p>
		{:else}
			<h3>{t.stats.top}</h3>
			<ol class="top" data-stats-top>
				<!-- Kanavilla ei ole sivua (itemId null) ja nimi voi toistua (yksityiset, samanniminen kanava): avain järjestyksestä. -->
				{#each data.katsotuimmat as row, i (row.laji + ':' + (row.itemId ?? `#${i}`))}
					<li>
						<span class="rank">{i + 1}</span>
						<span class="what">
							{#if row.itemId}<a href={`/kohde/${row.itemId}`}>{row.otsikko}</a>{:else}{row.otsikko}{/if}
							<span class="sub">{t.stats.kinds[row.laji] ?? row.laji} · {row.profiilit.join(', ')}</span>
						</span>
						<span class="num">{t.stats.times(row.kerrat)}</span>
						<span class="num muted">{row.sekunnit ? duration(row.sekunnit) : ''}</span>
					</li>
				{/each}
			</ol>

			<h3>{t.stats.byProfile}</h3>
			<table data-stats-profiles>
				<tbody>
					{#each data.profiilit as p (p.profiili + p.tili)}
						<tr>
							<th scope="row">{who(p.profiili, p.tili)}</th>
							<td class="num">{t.stats.times(p.kerrat)}</td>
							<td class="num">{duration(p.sekunnit)}</td>
							<td class="muted">{when(p.viimeksi)}</td>
						</tr>
					{/each}
				</tbody>
			</table>

			<h3>{t.stats.byDevice}</h3>
			<table data-stats-devices>
				<tbody>
					{#each data.laitteet as d (d.laji + d.laite)}
						<tr>
							<th scope="row">{d.laite}<span class="sub">{t.stats.devices[d.laji] ?? d.laji}</span></th>
							<td class="num">{t.stats.times(d.kerrat)}</td>
							<td class="num">{duration(d.sekunnit)}</td>
							<td class="muted">{t.stats.homeAway(d.kotona, d.ulkona)}</td>
						</tr>
					{/each}
				</tbody>
			</table>

			{#if data.aikajana.length}
				<h3>{t.stats.timeline}</h3>
				<ol class="timeline" data-stats-timeline>
					{#each data.aikajana as e, i (e.aika + i)}
						<li class:now={e.nyt}>
							<time datetime={e.aika}>{when(e.aika)}</time>
							<span class="what">
								{#if e.itemId}<a href={`/kohde/${e.itemId}`}>{e.otsikko}</a>{:else}{e.otsikko}{/if}
								{#if e.tarkenne}<span class="sub">{e.tarkenne}</span>{/if}
								<span class="sub">
									{who(e.profiili, e.tili)} · {t.stats.kinds[e.laji] ?? e.laji} · {e.laite} · {e.koti ? t.stats.home : t.stats.away}{#if e.ip}{' · '}<span
											data-stats-ip>{e.ip}</span
										>{/if}
								</span>
							</span>
							<span class="num">{e.nyt ? t.stats.now : e.sekunnit ? duration(e.sekunnit) : ''}</span>
						</li>
					{/each}
				</ol>
			{/if}
		{/if}

		<p class="muted small" data-stats-retention>
			{#if data.tallennus.alkaen}{t.stats.since(day(data.tallennus.alkaen))}{/if}
			{t.stats.retention(data.tallennus.ipPaivaa, data.tallennus.tapahtumiaKk)}
		</p>
	{:else}
		<p class="muted">{t.app.loading}</p>
	{/if}

	<div class="history" data-stats-history>
		<h3>{t.stats.history}</h3>
		<p class="muted">{t.stats.historyIntro}</p>
		{#if history}
			<table>
				<tbody>
					{#each history.profiilit as p (p.profiili + p.tili)}
						<tr>
							<th scope="row">{who(p.profiili, p.tili)}</th>
							<td class="num">{t.stats.historyMovies(p.elokuvia)}</td>
							<td class="num">{t.stats.historyEpisodes(p.jaksoja)}</td>
							<td class="muted">{p.viimeisin ? `${t.stats.latest(p.viimeisin)}, ${day(p.viimeksi)}` : '–'}</td>
						</tr>
					{/each}
				</tbody>
			</table>
			<ol class="top">
				{#each history.katsotuimmat as row, i (row.laji + ':' + (row.itemId || `#${i}`))}
					<li>
						<span class="rank">{i + 1}</span>
						<span class="what">
							{#if row.itemId}<a href={`/kohde/${row.itemId}`}>{row.otsikko}</a>{:else}{row.otsikko}{/if}
							<span class="sub">{t.stats.kinds[row.laji] ?? row.laji} · {row.profiilit.join(', ')}</span>
						</span>
						<span class="num">{t.stats.times(row.kerrat)}</span>
					</li>
				{/each}
			</ol>
		{:else if historyFailed}
			<p class="notice error">{t.stats.failed}</p>
		{:else}
			<button class="btn" type="button" disabled={historyBusy} onclick={loadHistory} data-stats-history-load>{t.stats.historyShow}</button>
		{/if}
	</div>
</section>

<style>
	/* Sama osion ulkoasu kuin vikailmoituksissa ja toiveissa. */
	section {
		display: grid;
		gap: 1rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	h3 {
		font-size: var(--fs-m);
		margin-top: 0.6rem;
	}

	.filters {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}

	.chip {
		border: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		padding: 0.35rem 0.9rem;
		border-radius: 999px;
		cursor: pointer;
	}

	.chip[aria-checked='true'] {
		background: var(--night-3);
		color: var(--snow);
		border-color: var(--frost);
	}

	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
		gap: 0.8rem;
		margin: 0;
	}

	.cards div {
		background: var(--night-2, var(--night-3));
		border: 1px solid var(--line);
		border-radius: 0.8rem;
		padding: 0.8rem 1rem;
	}

	.cards dt {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.cards dd {
		margin: 0.2rem 0 0;
		font-size: var(--fs-l);
		font-weight: 650;
		color: var(--snow);
	}

	.top,
	.timeline {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.5rem;
	}

	.top li,
	.timeline li {
		display: grid;
		grid-template-columns: auto 1fr auto auto;
		gap: 0.8rem;
		align-items: baseline;
		padding: 0.45rem 0;
		border-bottom: 1px solid var(--line);
	}

	.timeline li {
		grid-template-columns: 8.5rem 1fr auto;
	}

	.timeline li.now {
		border-left: 3px solid var(--sun);
		padding-left: 0.6rem;
	}

	.rank {
		color: var(--frost);
		min-width: 1.5rem;
		text-align: right;
	}

	.what {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.sub {
		display: block;
		color: var(--frost);
		font-size: var(--fs-s);
		font-weight: 400;
	}

	.num {
		text-align: right;
		white-space: nowrap;
	}

	time {
		color: var(--frost);
		font-size: var(--fs-s);
	}

	table {
		width: 100%;
		border-collapse: collapse;
	}

	th,
	td {
		text-align: left;
		padding: 0.45rem 0.6rem 0.45rem 0;
		border-bottom: 1px solid var(--line);
		vertical-align: baseline;
	}

	th {
		font-weight: 600;
	}

	td.num {
		text-align: right;
	}

	.history {
		display: grid;
		gap: 0.8rem;
	}

	.small {
		font-size: var(--fs-s);
	}

	@media (max-width: 40rem) {
		.timeline li {
			grid-template-columns: 1fr auto;
		}

		.timeline time {
			grid-column: 1 / -1;
		}
	}
</style>
