<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { del, get, post, sized } from '$lib/api';
	import { runtime } from '$lib/format';
	import { dateLocale, t, timeOfDay } from '$lib/i18n';
	import { isOnAir, livetv, progressOf } from '$lib/livetv.svelte';
	import { session } from '$lib/session.svelte';
	import type { Channel, Guide, PrivateChannels, Program, Recording, SeriesTimer, Timer } from '$lib/types';
	import ChannelMark from '$lib/components/ChannelMark.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import ProgramSheet from '$lib/components/ProgramSheet.svelte';
	import OmatKanavat from '$lib/components/OmatKanavat.svelte';
	import YksityinenPin from '$lib/components/YksityinenPin.svelte';

	type View = 'nyt' | 'opas' | 'tallenteet' | 'omat';
	const VIEWS: View[] = ['nyt', 'opas', 'tallenteet', 'omat'];
	// beta.27: omat kanavat hallitaan tilin pääprofiililla selaimessa.
	const canOwn = $derived(session.me?.profile?.kind === 'owner' && session.me?.kind !== 'laite');

	const view = $derived<View>(VIEWS.includes(page.url.searchParams.get('nakyma') as View) ? (page.url.searchParams.get('nakyma') as View) : 'nyt');

	// beta.15: oppaan luokat. Elokuvat ja urheilu aikajärjestyksessä kanavien yli koko oppaasta.
	type Kind = 'movie' | 'sports';
	const KIND_PARAM: Record<Kind, string> = { movie: 'elokuvat', sports: 'urheilu' };
	const kind = $derived<Kind | null>(
		page.url.searchParams.get('luokka') === 'elokuvat' ? 'movie' : page.url.searchParams.get('luokka') === 'urheilu' ? 'sports' : null
	);

	let now = $state(Date.now());
	let sheet = $state<ProgramSheet>();

	// ------------------------------------------------------------------ nyt
	let channels = $state<Channel[]>([]);
	let chStatus = $state<'loading' | 'ready' | 'error'>('loading');
	// beta.31: yksityiset omat kanavat (avaus PIN-koodilla tällä laitteella).
	let yksityiset = $state<PrivateChannels | null>(null);
	let pinDialog = $state<YksityinenPin>();

	async function loadChannels(): Promise<void> {
		try {
			const r = await get<{ channels: Channel[]; privateChannels?: PrivateChannels }>('/api/livetv/channels');
			channels = r.channels;
			yksityiset = r.privateChannels ?? null;
			chStatus = 'ready';
		} catch {
			chStatus = 'error';
		}
	}

	async function lukitse(): Promise<void> {
		await post('/api/livetv/omat/yksityisyys/lukitse').catch(() => {});
		await loadChannels();
	}

	// ------------------------------------------------------------------ opas
	/** Opas näyttää kuusi tuntia; aikajana alkaa puolen tunnin tasalta. */
	const HOURS = 6;
	const PX_PER_MIN = 5;
	let guide = $state<Guide | null>(null);
	let guideStart = $state(halfHourFloor(Date.now() - 30 * 60_000));
	let guideStatus = $state<'loading' | 'ready' | 'error'>('loading');
	let grid = $state<HTMLDivElement>();

	function halfHourFloor(ms: number): number {
		const d = new Date(ms);
		d.setSeconds(0, 0);
		d.setMinutes(d.getMinutes() < 30 ? 0 : 30);
		return d.getTime();
	}

	async function loadGuide(): Promise<void> {
		guideStatus = 'loading';
		try {
			guide = await get<Guide>(`/api/livetv/guide?start=${encodeURIComponent(new Date(guideStart).toISOString())}&hours=${HOURS}`);
			guideStatus = 'ready';
		} catch {
			guideStatus = 'error';
		}
	}

	const ticks = $derived(Array.from({ length: HOURS * 2 }, (_, i) => guideStart + i * 30 * 60_000));
	const guideEnd = $derived(guideStart + HOURS * 3600_000);
	const nowX = $derived(((now - guideStart) / 60_000) * PX_PER_MIN);

	function cell(p: Program): { left: number; width: number } {
		const s = Math.max(Date.parse(p.start), guideStart);
		const e = Math.min(Date.parse(p.end), guideEnd);
		return { left: ((s - guideStart) / 60_000) * PX_PER_MIN, width: Math.max(0, ((e - s) / 60_000) * PX_PER_MIN) };
	}

	function programsOf(id: string): Program[] {
		return (guide?.programs ?? []).filter((p) => p.channelId === id && Date.parse(p.end) > guideStart && Date.parse(p.start) < guideEnd);
	}

	function shiftGuide(hours: number): void {
		guideStart = halfHourFloor(guideStart + hours * 3600_000);
		loadGuide();
	}

	function dayStart(offset: number): number {
		const d = new Date();
		d.setHours(0, 0, 0, 0);
		d.setDate(d.getDate() + offset);
		return d.getTime();
	}

	const days = $derived(
		Array.from({ length: 8 }, (_, i) => ({
			offset: i,
			label: i === 0 ? t.livetv.today : i === 1 ? t.livetv.tomorrow : new Date(dayStart(i)).toLocaleDateString(dateLocale, { weekday: 'short', day: 'numeric', month: 'numeric' })
		}))
	);
	const activeDay = $derived(Math.floor((guideStart - dayStart(0)) / 86_400_000));

	function pickDay(offset: number): void {
		// Tänään: nykyhetki; muut päivät alkavat klo 18 (ilta-ohjelmisto ensin).
		guideStart = offset === 0 ? halfHourFloor(Date.now() - 30 * 60_000) : dayStart(offset) + 18 * 3600_000;
		loadGuide();
	}

	/** Vieritetään vain, jos nykyhetki ei muuten näkyisi (kapea näyttö): leveällä
	 *  näytöllä käynnissä olevien ohjelmien nimet näkyvät alusta asti. */
	async function scrollToNow(): Promise<void> {
		await tick();
		if (!grid) return;
		const lane = grid.clientWidth - (grid.querySelector<HTMLElement>('.chcell')?.offsetWidth ?? 0);
		grid.scrollLeft = nowX > lane * 0.6 ? Math.max(0, nowX - lane * 0.3) : 0;
	}

	let catGuide = $state<Guide | null>(null);
	let catStatus = $state<'loading' | 'ready' | 'error'>('loading');

	async function loadCategory(k: Kind): Promise<void> {
		catStatus = 'loading';
		try {
			const g = await get<Guide>(`/api/livetv/guide?kind=${k}`);
			if (k !== kind) return;
			catGuide = g;
			catStatus = 'ready';
		} catch {
			catStatus = 'error';
		}
	}

	function setKind(k: Kind | null): void {
		const url = new URL(page.url);
		if (k) url.searchParams.set('luokka', KIND_PARAM[k]);
		else url.searchParams.delete('luokka');
		goto(url, { replaceState: true, keepFocus: true, noScroll: true });
	}

	/** Tulevat ja käynnissä olevat, alkamisajan mukaan, päivittäin ryhmiteltyinä. */
	const catDays = $derived.by(() => {
		const list = (catGuide?.programs ?? []).filter((p) => Date.parse(p.end) > now).sort((a, b) => Date.parse(a.start) - Date.parse(b.start) || channelName(a.channelId).localeCompare(channelName(b.channelId)));
		const out: { key: string; label: string; items: Program[] }[] = [];
		for (const p of list) {
			const d = new Date(Math.max(Date.parse(p.start), now));
			d.setHours(0, 0, 0, 0);
			const offset = Math.round((d.getTime() - dayStart(0)) / 86_400_000);
			const key = String(offset);
			const label = offset <= 0 ? t.livetv.today : offset === 1 ? t.livetv.tomorrow : d.toLocaleDateString(dateLocale, { weekday: 'long', day: 'numeric', month: 'numeric' });
			const last = out[out.length - 1];
			if (last?.key === key) last.items.push(p);
			else out.push({ key, label, items: [p] });
		}
		return out;
	});

	function channelOf(id: string): Channel | undefined {
		return (catGuide?.channels ?? guide?.channels ?? channels).find((c) => c.id === id);
	}

	// ------------------------------------------------------------------ tallenteet
	let recordings = $state<Recording[]>([]);
	let canDelete = $state(false);
	let timers = $state<Timer[]>([]);
	let seriesTimers = $state<SeriesTimer[]>([]);
	let recStatus = $state<'loading' | 'ready' | 'error'>('loading');

	async function loadRecordings(): Promise<void> {
		recStatus = 'loading';
		try {
			const [r, tm] = await Promise.all([
				get<{ items: Recording[]; canDelete: boolean }>('/api/livetv/recordings'),
				get<{ timers: Timer[]; seriesTimers: SeriesTimer[] }>('/api/livetv/timers')
			]);
			recordings = r.items;
			canDelete = r.canDelete;
			timers = tm.timers.filter((x) => Date.parse(x.end) > Date.now());
			seriesTimers = tm.seriesTimers;
			recStatus = 'ready';
		} catch {
			recStatus = 'error';
		}
	}

	async function removeRecording(r: Recording): Promise<void> {
		if (!confirm(t.livetv.deleteConfirm(r.name))) return;
		await del(`/api/livetv/recordings/${r.id}`).catch(() => {});
		loadRecordings();
	}

	async function cancelTimer(x: Timer): Promise<void> {
		await del(`/api/livetv/timers/${x.id}`).catch(() => {});
		loadRecordings();
	}

	async function cancelSeries(x: SeriesTimer): Promise<void> {
		await del(`/api/livetv/series-timers/${x.id}`).catch(() => {});
		loadRecordings();
	}

	// ------------------------------------------------------------------ yhteiset

	function channelName(id: string): string {
		return (guide?.channels ?? catGuide?.channels ?? channels).find((c) => c.id === id)?.name ?? '';
	}

	function openProgram(p: Program): void {
		sheet?.show(p, channelName(p.channelId));
	}

	function onProgramChange(p: Program): void {
		// 1.11.0: omien kanavien ohjelmissa sama tunniste voi olla usealla kanavalla (sama opas).
		const same = (x: Program) => x.id === p.id && x.channelId === p.channelId;
		if (guide) guide.programs = guide.programs.map((x) => (same(x) ? p : x));
		if (catGuide) catGuide.programs = catGuide.programs.map((x) => (same(x) ? p : x));
		channels = channels.map((c) => (c.now?.id === p.id ? { ...c, now: p } : c));
	}

	function setView(v: View): void {
		const url = new URL(page.url);
		if (v === 'nyt') url.searchParams.delete('nakyma');
		else url.searchParams.set('nakyma', v);
		if (v !== 'opas') url.searchParams.delete('luokka');
		goto(url, { replaceState: true, keepFocus: true, noScroll: true });
	}

	function minutesUntil(iso: string): number {
		return Math.round((Date.parse(iso) - now) / 60_000);
	}

	$effect(() => {
		if (!livetv.enabled) return;
		if (view === 'nyt') loadChannels();
		else if (view === 'opas' && kind) loadCategory(kind);
		else if (view === 'opas') loadGuide().then(scrollToNow);
		else if (view === 'tallenteet') loadRecordings();
	});

	onMount(() => {
		const clock = setInterval(() => (now = Date.now()), 30_000);
		// Nyt-näkymä päivittyy minuutin välein: ohjelmat vaihtuvat ja edistyminen kasvaa.
		const refresh = setInterval(() => {
			if (view === 'nyt') loadChannels();
		}, 60_000);
		return () => {
			clearInterval(clock);
			clearInterval(refresh);
		};
	});
</script>

<svelte:head>
	<title>{t.livetv.title} – {session.appName}</title>
</svelte:head>

<div class="page tv">
	<header class="top">
		<h1 class="title-font">{t.livetv.title}</h1>
		<nav class="tabs" aria-label={t.livetv.title}>
			<button type="button" class:on={view === 'nyt'} aria-current={view === 'nyt' ? 'page' : undefined} onclick={() => setView('nyt')}>{t.livetv.now}</button>
			<button type="button" class:on={view === 'opas'} aria-current={view === 'opas' ? 'page' : undefined} onclick={() => setView('opas')}>{t.livetv.guide}</button>
			<button type="button" class:on={view === 'tallenteet'} aria-current={view === 'tallenteet' ? 'page' : undefined} onclick={() => setView('tallenteet')}>{t.livetv.recordings}</button>
			{#if canOwn}
				<button type="button" class:on={view === 'omat'} aria-current={view === 'omat' ? 'page' : undefined} onclick={() => setView('omat')} data-omat-valilehti>{t.omat.tab}</button>
			{/if}
		</nav>
	</header>

	{#if !livetv.enabled}
		<p class="notice">{t.item.notFound}</p>
	{:else if view === 'nyt'}
		{#if chStatus === 'error'}
			<p class="notice error" role="alert">{t.app.offline}</p>
			<button class="btn" type="button" onclick={loadChannels}>{t.app.retry}</button>
		{:else if chStatus === 'loading'}
			<div class="ghosts" aria-busy="true">{#each Array(4) as _, i (i)}<div class="ghost"></div>{/each}</div>
		{:else if channels.length === 0}
			<p class="notice">{t.livetv.noChannels}</p>
		{:else}
			<ol class="channels">
				{#each channels as c, i (c.id)}
					{@const p = progressOf(c.now, now)}
					{#if c.other && !c.own && !channels[i - 1]?.other}
						<li class="divider" role="presentation"><h2 class="sub">{t.livetv.otherChannels}</h2></li>
					{/if}
					{#if c.own && !c.shared && !channels[i - 1]?.own}
						<li class="divider" role="presentation" data-omat-ryhma><h2 class="sub">{t.livetv.ownChannels}</h2></li>
					{/if}
					{#if c.shared && !channels[i - 1]?.shared}
						<li class="divider" role="presentation" data-jaetut-ryhma><h2 class="sub">{t.livetv.sharedChannels}</h2></li>
					{/if}
					<li>
						<a class="band" href={`/tv/${c.id}`} data-autofocus={i === 0 || undefined}>
							<ChannelMark name={c.name} number={c.number} image={c.image} size="l" />
							<span class="onair">
								<span class="name">{c.name}{#if c.private}<span class="yks" title={t.yksityinen.badge} aria-label={t.yksityinen.badge}><Icon name="lock" size="0.85em" /></span>{/if}{#if c.shared && c.owner}<span class="owner" data-jaettu-omistaja> · {t.livetv.sharedBy(c.owner)}</span>{/if}</span>
								{#if c.works === false}
									<span class="prog muted" data-ei-toistu title={c.problem ?? ''}>{t.livetv.notWorking}</span>
									<span class="time">{c.problem ?? ''}</span>
								{:else if c.now}
									<span class="prog title-font">{c.now.name}</span>
									<span class="time">
										{timeOfDay(c.now.start)}–{timeOfDay(c.now.end)}
										<span class="left">{t.livetv.minutesLeft(Math.max(0, Math.round((Date.parse(c.now.end) - now) / 60_000)))}</span>
										{#if c.now.timerId}<span class="rec"><Icon name="record" size="0.75em" />{t.livetv.recordingNow}</span>{/if}
									</span>
									<span class="track" aria-hidden="true"><span class="fill" style:--p={p}></span></span>
								{:else}
									<span class="prog muted">{t.livetv.nothing}</span>
								{/if}
							</span>
							<span class="nexts">
								{#each (c.upcoming ?? []).slice(0, 2) as n (n.id)}
									<span class="next"><span class="at">{timeOfDay(n.start)}</span> {n.name}</span>
								{/each}
							</span>
						</a>
						{#if c.now}
							<button class="info" type="button" onclick={() => sheet?.show(c.now!, c.name)} aria-label={`${c.now.name}, ${t.livetv.details}`}>
								<Icon name="chevronRight" size="1.3em" />
							</button>
						{/if}
					</li>
				{/each}
			</ol>
		{/if}
		{#if chStatus === 'ready' && yksityiset?.available}
			<div class="yksityiset" data-yksityiset={yksityiset.unlocked ? 'auki' : 'lukossa'}>
				{#if yksityiset.unlocked}
					<span><Icon name="lock" size="0.9em" /> {t.yksityinen.title} · {t.yksityinen.rowOpen(timeOfDay(yksityiset.until ?? ''))}</span>
					<button class="btn quiet" type="button" onclick={lukitse} data-yksityiset-lukitse>{t.yksityinen.lock}</button>
				{:else}
					<button class="btn" type="button" onclick={() => pinDialog?.open('avaa')} data-yksityiset-avaa>
						<Icon name="lock" size="0.9em" /> {t.yksityinen.title} · {t.yksityinen.rowHint}
					</button>
				{/if}
			</div>
		{/if}
	{:else if view === 'omat'}
		{#if canOwn}
			<OmatKanavat />
		{:else}
			<p class="notice">{t.omat.onlyOwner}</p>
		{/if}
	{:else if view === 'opas'}
		<div class="kinds" role="group" aria-label={t.livetv.category}>
			<button type="button" class="chip" class:on={!kind} aria-pressed={!kind} onclick={() => setKind(null)}>{t.livetv.all}</button>
			<button type="button" class="chip" class:on={kind === 'movie'} aria-pressed={kind === 'movie'} onclick={() => setKind('movie')}>{t.livetv.movies}</button>
			<button type="button" class="chip" class:on={kind === 'sports'} aria-pressed={kind === 'sports'} onclick={() => setKind('sports')}>{t.livetv.sportsList}</button>
		</div>
		{#if kind}
			{#if catStatus === 'error'}
				<p class="notice error" role="alert">{t.app.offline}</p>
				<button class="btn" type="button" onclick={() => loadCategory(kind)}>{t.app.retry}</button>
			{:else if catStatus === 'loading'}
				<div class="ghosts" aria-busy="true">{#each Array(4) as _, i (i)}<div class="ghost"></div>{/each}</div>
			{:else if catDays.length === 0}
				<p class="notice">{t.livetv.noneIn(kind)}</p>
			{:else}
				{#each catDays as day (day.key)}
					<section class="catday" aria-labelledby={`paiva-${day.key}`}>
						<h2 id={`paiva-${day.key}`} class="sub">{day.label}</h2>
						<ul class="catlist">
							{#each day.items as pr (pr.id)}
								{@const ch = channelOf(pr.channelId)}
								{@const air = isOnAir(pr, now)}
								<li>
									<button type="button" class="catrow" class:air onclick={() => openProgram(pr)}>
										<span class="when">
											<span class="at">{timeOfDay(pr.start)}</span>
											<span class="till">–{timeOfDay(pr.end)}</span>
										</span>
										{#if ch}<ChannelMark name={ch.name} number={ch.number} image={ch.image} size="s" />{:else}<span class="mark"></span>{/if}
										<span class="what">
											<span class="pt title-font">{pr.name}</span>
											<span class="ps">
												{[ch?.name, pr.episodeTitle, pr.year ? String(pr.year) : null].filter(Boolean).join(' · ')}
												{#if air}<span class="live">{t.livetv.onNow}</span>{/if}
												{#if pr.timerId}<span class="recnow"><Icon name="record" size="0.75em" />{t.livetv.recordingScheduled}</span>{/if}
											</span>
										</span>
										<Icon name="chevronRight" size="1.1em" />
									</button>
								</li>
							{/each}
						</ul>
					</section>
				{/each}
				<p class="catnote">{t.livetv.categoryNote}</p>
			{/if}
		{:else}
		<div class="guidebar">
			<div class="days" role="group" aria-label={t.livetv.guide}>
				{#each days as d (d.offset)}
					<button type="button" class="chip" class:on={activeDay === d.offset} onclick={() => pickDay(d.offset)}>{d.label}</button>
				{/each}
			</div>
			<div class="shift">
				<button class="btn quiet" type="button" onclick={() => shiftGuide(-3)}><Icon name="chevronLeft" />{t.livetv.earlier}</button>
				<button class="btn quiet" type="button" onclick={() => pickDay(0)}>{t.livetv.jumpNow}</button>
				<button class="btn quiet" type="button" onclick={() => shiftGuide(3)}>{t.livetv.later}<Icon name="chevronRight" /></button>
			</div>
		</div>
		{#if guideStatus === 'error'}
			<p class="notice error" role="alert">{t.app.offline}</p>
		{:else if guide}
			<div class="grid" bind:this={grid} aria-busy={guideStatus === 'loading'}>
				<div class="canvas" style:--w={`${HOURS * 60 * PX_PER_MIN}px`}>
					<div class="ruler" aria-hidden="true">
						<span class="corner"></span>
						<div class="ticks">
							{#each ticks as tk (tk)}
								<span class="tick" style:left={`${((tk - guideStart) / 60_000) * PX_PER_MIN}px`}>{timeOfDay(new Date(tk).toISOString())}</span>
							{/each}
						</div>
					</div>
					{#each guide.channels as c, gi (c.id)}
						{#if c.other && !guide.channels[gi - 1]?.other}
							<div class="divrow"><h2 class="sub">{t.livetv.otherChannels}</h2></div>
						{/if}
						<div class="row">
							<a class="chcell" href={`/tv/${c.id}`} aria-label={`${c.name}, ${t.livetv.watch}`}>
								<ChannelMark name={c.name} number={c.number} image={c.image} size="s" />
								{#if !c.image}<span class="chname">{c.name}</span>{/if}
							</a>
							<div class="lane">
								{#each programsOf(c.id) as pr (pr.id)}
									{@const g = cell(pr)}
									<button
										type="button"
										class="prog"
										class:air={isOnAir(pr, now)}
										class:past={Date.parse(pr.end) <= now}
										class:rec={!!pr.timerId}
										style:left={`${g.left}px`}
										style:width={`${g.width}px`}
										onclick={() => openProgram(pr)}
										title={pr.name}
									>
										<span class="pt">{pr.name}</span>
										<span class="ps">{timeOfDay(pr.start)}{#if pr.timerId} · <Icon name="record" size="0.7em" />{/if}</span>
									</button>
								{/each}
							</div>
						</div>
					{/each}
					{#if nowX > 0 && nowX < HOURS * 60 * PX_PER_MIN}
						<div class="nowline" style:left={`calc(var(--ch-w) + ${nowX}px)`} aria-hidden="true"></div>
					{/if}
				</div>
			</div>
		{:else}
			<div class="ghosts" aria-busy="true">{#each Array(4) as _, i (i)}<div class="ghost"></div>{/each}</div>
		{/if}
		{/if}
	{:else}
		{#if recStatus === 'error'}
			<p class="notice error" role="alert">{t.app.offline}</p>
		{:else if recStatus === 'loading'}
			<div class="ghosts" aria-busy="true">{#each Array(3) as _, i (i)}<div class="ghost"></div>{/each}</div>
		{:else}
			<section aria-labelledby="tallenteet">
				<h2 id="tallenteet" class="sect">{t.livetv.recordings}</h2>
				{#if recordings.length === 0}
					<p class="notice">{t.livetv.noRecordings}</p>
				{:else}
					<ul class="recs">
						{#each recordings as r (r.id)}
							<li>
								<a class="recrow" href={`/katso/${r.id}`}>
									{#if r.images?.poster}
										<img class="juliste" src={sized(r.images.poster, 56)} alt="" loading="lazy" data-tallenne-juliste />
									{:else}
										<span class="play" aria-hidden="true"><Icon name="play" size="1em" /></span>
									{/if}
									<span class="what">
										<span class="rt title-font">{r.name}{#if r.year}{' '}<span class="vuosi">({r.year})</span>{/if}</span>
										<span class="rs">
											{[r.channelName, r.recordedAt ? new Date(r.recordedAt).toLocaleDateString(dateLocale, { weekday: 'short', day: 'numeric', month: 'numeric' }) + ' ' + timeOfDay(r.recordedAt) : null, runtime(r.runtimeTicks)].filter(Boolean).join(' · ')}
											{#if r.inProgress}<span class="recnow"><Icon name="record" size="0.75em" />{t.livetv.recordingNow}</span>{/if}
										</span>
									</span>
									{#if r.userData?.progress}<span class="mini" aria-hidden="true"><span style:--p={r.userData.progress}></span></span>{/if}
								</a>
								<a class="icon del tiedot" href={`/kohde/${r.id}`} aria-label={`${t.tallenne.tiedot}: ${r.name}`} data-tallenne-tiedot>
									<Icon name="chevronRight" size="1.15em" />
								</a>
								{#if canDelete}
									<button class="icon del" type="button" onclick={() => removeRecording(r)} aria-label={`${t.livetv.deleteRecording}: ${r.name}`}>
										<Icon name="trash" size="1.15em" />
									</button>
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
			</section>

			<section aria-labelledby="ajastetut">
				<h2 id="ajastetut" class="sect">{t.livetv.upcoming}</h2>
				{#if timers.length === 0}
					<p class="muted">{t.livetv.noUpcoming}</p>
				{:else}
					<ul class="timers">
						{#each timers as x (x.id)}
							<li>
								<span class="tw">
									<span class="tday">{new Date(x.start).toLocaleDateString(dateLocale, { weekday: 'short', day: 'numeric', month: 'numeric' })}</span>
									<span class="ttime">{timeOfDay(x.start)}</span>
								</span>
								<span class="tn">
									<span>{x.name}</span>
									<span class="muted">{[x.channelName, x.episodeTitle].filter(Boolean).join(' · ')}{#if minutesUntil(x.start) > 0 && minutesUntil(x.start) < 120} · {t.livetv.startsIn(minutesUntil(x.start))}{/if}</span>
								</span>
								{#if livetv.canManage}
									<button class="btn quiet" type="button" onclick={() => cancelTimer(x)}>{t.livetv.cancelRecording}</button>
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
				{#if seriesTimers.length}
					<h3 class="sub">{t.livetv.seriesRules}</h3>
					<ul class="timers">
						{#each seriesTimers as x (x.id)}
							<li>
								<span class="tw"><Icon name="series" size="1.2em" /></span>
								<span class="tn"><span>{x.name}</span><span class="muted">{x.channelName ?? ''}</span></span>
								{#if livetv.canManage}
									<button class="btn quiet" type="button" onclick={() => cancelSeries(x)}>{t.livetv.cancelSeries}</button>
								{/if}
							</li>
						{/each}
					</ul>
				{/if}
			</section>
		{/if}
	{/if}
</div>

<ProgramSheet bind:this={sheet} onchange={onProgramChange} />
<YksityinenPin bind:this={pinDialog} unohtui={canOwn} ondone={() => loadChannels()} />

<style>
	.tv {
		padding-top: 6.4rem;
		--ch-w: 9.5rem;
	}

	.top {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		justify-content: space-between;
		gap: 1rem 2rem;
		margin-bottom: 1.6rem;
	}

	h1 {
		font-size: var(--fs-2xl);
	}

	.tabs {
		display: flex;
		gap: 0.3rem;
		padding: 0.25rem;
		border-radius: 99px;
		border: 1px solid var(--line);
		background: var(--night-1);
	}

	.tabs button {
		min-height: 2.4rem;
		padding: 0.3rem 1.1rem;
		border: 0;
		border-radius: 99px;
		background: transparent;
		color: var(--frost);
		font-weight: 600;
		cursor: pointer;
	}

	.tabs button.on {
		background: var(--snow);
		color: var(--night-0);
	}

	/* ---------------------------------------------------------- nyt */

	.channels {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.8rem;
	}

	/* beta.24: Muut kanavat -väliotsikko listassa ja oppaassa. */
	.channels li.divider {
		display: block;
		border: 0;
		background: none;
		padding: 0;
	}

	.channels li.divider .sub {
		margin: 1.2rem 0 0.1rem;
	}

	.divrow {
		position: sticky;
		left: 0;
		width: var(--ch-w);
		padding: 0.2rem 0.6rem;
	}

	.divrow .sub {
		margin: 1rem 0 0.4rem;
		white-space: nowrap;
	}

	.channels li {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: stretch;
		border-radius: 14px;
		border: 1px solid var(--line);
		background: color-mix(in oklab, var(--night-1) 88%, transparent);
		overflow: hidden;
	}

	.band {
		display: grid;
		grid-template-columns: auto minmax(0, 1.4fr) minmax(0, 1fr);
		align-items: center;
		gap: 1.4rem;
		padding: 1rem 1.2rem;
		transition: background 0.15s var(--ease);
	}

	.band:hover,
	.band:focus-visible {
		background: var(--night-2);
	}

	.band:focus-visible {
		outline-offset: -3px;
	}

	.onair {
		display: grid;
		gap: 0.2rem;
		min-width: 0;
	}

	.name {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.yks {
		margin-left: 0.4em;
		color: var(--sun);
	}

	.owner {
		font-size: var(--fs-s);
		color: var(--mist);
		font-weight: normal;
	}

	.yksityiset {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.8rem;
		margin-top: 1.2rem;
		color: var(--frost);
	}

	.prog {
		font-size: var(--fs-xl);
		line-height: 1.15;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.time {
		display: flex;
		flex-wrap: wrap;
		gap: 0.2rem 0.8rem;
		font-size: var(--fs-s);
		font-variant-numeric: tabular-nums;
		color: var(--snow);
	}

	.left {
		color: var(--mist);
	}

	.rec,
	.recnow {
		display: inline-flex;
		align-items: center;
		gap: 0.3rem;
		color: var(--lingon);
		font-weight: 600;
	}

	.track {
		position: relative;
		height: 2px;
		margin-top: 0.45rem;
		background: var(--line);
		border-radius: 2px;
	}

	.fill {
		position: absolute;
		inset: 0 auto 0 0;
		width: calc(var(--p) * 100%);
		background: linear-gradient(90deg, transparent, var(--sun) 40%, color-mix(in oklab, var(--sun) 60%, white));
		box-shadow: 0 0 10px var(--sun-soft);
	}

	.nexts {
		display: grid;
		gap: 0.35rem;
		min-width: 0;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.next {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.at {
		color: var(--snow);
		font-variant-numeric: tabular-nums;
		margin-right: 0.3rem;
	}

	.info {
		display: grid;
		place-items: center;
		width: 3.4rem;
		border: 0;
		border-left: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		cursor: pointer;
	}

	.info:hover {
		background: var(--night-2);
		color: var(--snow);
	}

	@media (max-width: 46rem) {
		.band {
			grid-template-columns: auto minmax(0, 1fr);
			gap: 1rem;
		}

		.nexts {
			grid-column: 1 / -1;
		}

		.prog {
			font-size: var(--fs-l);
		}
	}

	/* ---------------------------------------------------------- opas */

	.guidebar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 0.8rem;
		margin-bottom: 1rem;
	}

	.days {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
	}

	.chip {
		min-height: 2.3rem;
		padding: 0.25rem 0.9rem;
		border-radius: 99px;
		border: 1px solid var(--line);
		background: transparent;
		color: var(--frost);
		cursor: pointer;
		text-transform: capitalize;
	}

	.chip.on {
		border-color: var(--sun);
		color: var(--snow);
		background: var(--sun-soft);
	}

	.shift {
		display: flex;
		gap: 0.2rem;
	}

	/* ---------------------------------------------------------- luokat (beta.15) */

	.kinds {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin-bottom: 0.9rem;
	}

	.catday + .catday {
		margin-top: 0.6rem;
	}

	.catlist {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.2rem;
	}

	.catrow {
		width: 100%;
		display: grid;
		grid-template-columns: 4.6rem auto minmax(0, 1fr) auto;
		align-items: center;
		gap: 0.9rem;
		padding: 0.7rem 0.9rem;
		border: 0;
		border-radius: 12px;
		background: transparent;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}

	.catrow:hover,
	.catrow:focus-visible {
		background: var(--night-2);
	}

	.catrow.air {
		background: color-mix(in oklab, var(--sun) 9%, transparent);
	}

	.when {
		display: grid;
		font-variant-numeric: tabular-nums;
	}

	.when .at {
		font-size: var(--fs-m);
		color: var(--snow);
	}

	.when .till {
		font-size: var(--fs-xs);
		color: var(--frost);
	}

	.catrow .what {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.catrow .pt {
		font-size: var(--fs-m);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.catrow .ps {
		color: var(--frost);
		font-size: var(--fs-s);
		display: flex;
		flex-wrap: wrap;
		gap: 0.2rem 0.6rem;
		align-items: center;
	}

	.catrow .live {
		color: var(--sun);
	}

	.catnote {
		margin-top: 1.4rem;
		color: var(--frost);
		font-size: var(--fs-xs);
		max-width: 40rem;
	}

	@media (max-width: 640px) {
		.catrow {
			grid-template-columns: 3.6rem minmax(0, 1fr) auto;
			gap: 0.7rem;
			padding: 0.6rem 0.4rem;
		}

		.catrow :global(.mark) {
			display: none;
		}
	}

	.grid {
		position: relative;
		overflow-x: auto;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
	}

	.canvas {
		position: relative;
		width: calc(var(--ch-w) + var(--w));
	}

	.ruler {
		position: sticky;
		top: 0;
		z-index: 3;
		display: flex;
		height: 2.2rem;
		border-bottom: 1px solid var(--line);
		background: var(--night-1);
	}

	.corner {
		position: sticky;
		left: 0;
		z-index: 4;
		width: var(--ch-w);
		flex: none;
		background: var(--night-1);
	}

	.ticks {
		position: relative;
		flex: 1;
	}

	.tick {
		position: absolute;
		top: 0.5rem;
		padding-left: 0.35rem;
		border-left: 1px solid var(--line);
		font-size: var(--fs-xs);
		color: var(--mist);
		font-variant-numeric: tabular-nums;
	}

	.row {
		display: flex;
		height: 4.6rem;
		border-bottom: 1px solid color-mix(in oklab, var(--line) 60%, transparent);
	}

	.chcell {
		position: sticky;
		left: 0;
		z-index: 2;
		display: flex;
		align-items: center;
		gap: 0.6rem;
		width: var(--ch-w);
		flex: none;
		padding: 0 0.7rem;
		background: var(--night-1);
		border-right: 1px solid var(--line);
	}

	.chname {
		font-size: var(--fs-s);
		font-weight: 600;
		line-height: 1.2;
	}

	.lane {
		position: relative;
		flex: 1;
	}

	.lane .prog {
		position: absolute;
		top: 0.35rem;
		bottom: 0.35rem;
		display: grid;
		align-content: center;
		gap: 0.1rem;
		padding: 0 0.6rem;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--night-2);
		color: var(--snow);
		text-align: left;
		overflow: hidden;
		/* clip ei tee solusta vierityssäiliötä: otsikko voi tarttua oppaan reunaan. */
		overflow: clip;
		cursor: pointer;
		font-size: var(--fs-s);
	}

	/* Jo alkaneen ohjelman nimi pysyy näkyvissä kanavasarakkeen vieressä. */
	.lane .prog .pt,
	.lane .prog .ps {
		position: sticky;
		left: calc(var(--ch-w) + 0.6rem);
		justify-self: start;
		max-width: 100%;
	}

	.lane .prog:hover {
		border-color: var(--frost);
	}

	.lane .prog.air {
		background: color-mix(in oklab, var(--sun) 14%, var(--night-2));
		border-color: color-mix(in oklab, var(--sun) 50%, var(--line));
	}

	.lane .prog.past {
		opacity: 0.55;
	}

	.lane .prog.rec {
		box-shadow: inset 3px 0 0 var(--lingon);
	}

	.pt {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		font-weight: 600;
	}

	.ps {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		color: var(--frost);
		font-size: var(--fs-xs);
		font-variant-numeric: tabular-nums;
	}

	/* Nyt-viiva: sama aurinko kuin horisontissa, pystyssä. */
	.nowline {
		position: absolute;
		top: 2.2rem;
		bottom: 0;
		width: 2px;
		margin-left: -1px;
		background: var(--sun);
		box-shadow: 0 0 12px 1px var(--sun-soft);
		pointer-events: none;
		z-index: 1;
	}

	/* ---------------------------------------------------------- tallenteet */

	.sect {
		font-size: var(--fs-l);
		margin: 0.4rem 0 0.9rem;
	}

	section + section {
		margin-top: 2.4rem;
	}

	.sub {
		font-size: var(--fs-m);
		color: var(--frost);
		margin: 1.4rem 0 0.6rem;
	}

	.recs,
	.timers {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.5rem;
	}

	.recs li {
		grid-template-columns: minmax(0, 1fr) auto auto !important;
	}
	.recs .juliste {
		width: 2.4rem;
		aspect-ratio: 2 / 3;
		border-radius: 5px;
		object-fit: cover;
	}
	.recs .vuosi {
		opacity: 0.7;
		font-weight: 400;
	}
	.recs .tiedot {
		margin-right: 0;
		color: inherit;
	}
	.recs .tiedot:hover {
		color: var(--sun);
	}

	.recs li,
	.timers li {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		align-items: center;
		gap: 0.6rem;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--night-1);
	}

	.recrow {
		position: relative;
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		align-items: center;
		gap: 0.9rem;
		padding: 0.8rem 1rem;
		border-radius: 12px;
	}

	.recrow:hover {
		background: var(--night-2);
	}

	.play {
		display: grid;
		place-items: center;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 50%;
		background: var(--snow);
		color: var(--night-0);
	}

	.what {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.rt {
		font-size: var(--fs-l);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.rs {
		display: flex;
		flex-wrap: wrap;
		gap: 0.2rem 0.7rem;
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.mini {
		position: absolute;
		left: 1rem;
		right: 1rem;
		bottom: 0.3rem;
		height: 2px;
		background: var(--line);
	}

	.mini span {
		display: block;
		height: 100%;
		width: calc(var(--p) * 100%);
		background: var(--sun);
	}

	.icon.del {
		display: grid;
		place-items: center;
		width: 2.8rem;
		height: 2.8rem;
		margin-right: 0.5rem;
		border: 0;
		border-radius: 50%;
		background: transparent;
		color: var(--frost);
		cursor: pointer;
	}

	.icon.del:hover {
		color: var(--lingon);
		background: var(--night-2);
	}

	.timers li {
		grid-template-columns: auto minmax(0, 1fr) auto;
		padding: 0.7rem 0.9rem;
		gap: 1rem;
	}

	.tw {
		display: grid;
		justify-items: center;
		min-width: 4.4rem;
		color: var(--frost);
		font-size: var(--fs-s);
		text-transform: capitalize;
	}

	.ttime {
		color: var(--snow);
		font-size: var(--fs-l);
		font-variant-numeric: tabular-nums;
	}

	.tn {
		display: grid;
		gap: 0.15rem;
		min-width: 0;
	}

	.tn > span:first-child {
		font-weight: 600;
	}

	.ghosts {
		display: grid;
		gap: 0.8rem;
	}

	.ghost {
		height: 6.4rem;
		border-radius: 14px;
		background: linear-gradient(90deg, var(--night-1), var(--night-2), var(--night-1));
		background-size: 200% 100%;
		animation: shimmer 1.6s ease-in-out infinite;
	}

	@keyframes shimmer {
		to {
			background-position: -200% 0;
		}
	}
</style>
