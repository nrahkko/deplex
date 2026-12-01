<script lang="ts">
	import { onMount } from 'svelte';
	import { get, post } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';

	// Televisiot ja TV-sovelluksen jakelu (beta.25, päätös 1.11.2026): televisiot päivittävät
	// Media TV -sovelluksen itse. Uusi versio menee ensin testitelevisioille (olohuoneen Philips),
	// muille vasta kun se julkaistaan tästä. Android ei salli paluuta vanhempaan versioon.

	type Paketti = { versionCode: number; versionName: string; koko: number; sha256: string };
	type Laite = {
		id: string;
		nimi: string;
		tili: string;
		versio: string | null;
		versionCode: number | null;
		automaattinen: boolean;
		ajanTasalla: boolean | null;
		nahty: string | null;
		testi: boolean;
	};
	type Tila = { paketti: Paketti | null; jakelu: boolean; vakaa: number | null; pysaytetty: boolean; laitteet: Laite[] };

	// beta.57: sama näkymä puhelinsovellukselle (`laji="mobiili"`, päätös 10.11.2026).
	let { onnotice, laji = 'tv' }: { onnotice?: (text: string) => void; laji?: 'tv' | 'mobiili' } = $props();
	const tx = $derived(laji === 'mobiili' ? { ...t.tvJakelu, ...t.mobiiliJakelu } : t.tvJakelu);
	const q = $derived(laji === 'mobiili' ? '?laji=mobiili' : '');
	let data = $state<Tila | null>(null);
	let failed = $state(false);
	let busy = $state(false);

	async function load(): Promise<void> {
		try {
			data = await get<Tila>(`/api/admin/tv${q}`);
			failed = false;
		} catch {
			failed = true;
		}
	}

	onMount(() => {
		load();
	});

	async function act(path: string, body: unknown, done: string): Promise<void> {
		busy = true;
		try {
			await post(`${path}${q}`, body);
			onnotice?.(done);
			await load();
		} catch {
			onnotice?.(tx.failed);
		} finally {
			busy = false;
		}
	}

	function when(iso: string | null): string {
		return iso ? new Date(iso).toLocaleString(dateLocale, { dateStyle: 'short', timeStyle: 'short' }) : '–';
	}

	const julkaistu = $derived(!!data?.paketti && data.vakaa === data.paketti.versionCode);
</script>

<section aria-labelledby="jakelu-{laji}" data-tv-admin={laji}>
	<h2 id="jakelu-{laji}">{tx.title}</h2>
	<p class="muted">{tx.intro}</p>

	{#if failed}
		<p class="notice error">{tx.failed}</p>
	{:else if data}
		{#if !data.jakelu}
			<p class="muted">{tx.off}</p>
		{:else if !data.paketti}
			<p class="notice error">{tx.noPackage}</p>
		{:else}
			<p data-tv-paketti>
				<strong>{tx.available(data.paketti.versionName)}</strong><br />
				<span class="muted">
					{#if data.pysaytetty}{tx.paused}{:else if julkaistu}{tx.toAll}{:else}{tx.toTesters}{/if}
				</span>
			</p>
			<div class="row">
				{#if !julkaistu}
					<button class="btn" type="button" disabled={busy} data-tv-julkaise
						onclick={() => act('/api/admin/tv/julkaise', { versionCode: data!.paketti!.versionCode }, tx.published)}
						>{tx.publish}</button
					>
				{/if}
				<button class="btn quiet" type="button" disabled={busy} data-tv-pysayta
					onclick={() => act('/api/admin/tv/pysayta', { pysaytetty: !data!.pysaytetty }, data!.pysaytetty ? tx.resumed : tx.stopped)}
					>{data.pysaytetty ? tx.resume : tx.stop}</button
				>
			</div>
		{/if}

		{#if data.laitteet.length === 0}
			<p class="muted">{tx.none}</p>
		{:else}
			<ul class="tvs">
				{#each data.laitteet as l (l.id)}
					<li data-tv-laite={l.id}>
						<p>
							<strong>{l.nimi}</strong> <span class="muted">· {l.tili}</span><br />
							<span class="muted">
								{l.versio ?? tx.unknownVersion}
								{#if l.ajanTasalla === true} · {tx.upToDate}{:else if l.ajanTasalla === false} · {tx.behind}{/if}
								{#if !l.automaattinen && l.versio} · {tx.manual}{/if}
								· {tx.seen(when(l.nahty))}
							</span>
						</p>
						<label class="test">
							<input type="checkbox" checked={l.testi} disabled={busy}
								onchange={(e) => act('/api/admin/tv/testilaite', { laite: l.id, testi: (e.currentTarget as HTMLInputElement).checked }, tx.saved)} />
							{tx.tester}
						</label>
					</li>
				{/each}
			</ul>
		{/if}
	{:else}
		<p class="muted">{t.app.loading}</p>
	{/if}
</section>

<style>
	/* Sama osion ulkoasu kuin tilastoissa ja toiveissa. */
	section {
		display: grid;
		gap: 1rem;
		padding-top: 1.6rem;
		border-top: 1px solid var(--line);
	}

	h2 {
		font-size: var(--fs-l);
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
	}

	.tvs {
		list-style: none;
		padding: 0;
		margin: 0;
		display: grid;
		gap: 0.8rem;
	}

	.tvs li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 1rem;
		flex-wrap: wrap;
	}

	.tvs p {
		margin: 0;
	}

	.test {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		white-space: nowrap;
	}
</style>
