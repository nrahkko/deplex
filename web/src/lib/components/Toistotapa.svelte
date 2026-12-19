<script lang="ts">
	// 0.41.0: toistotapa ja muunnoksen syyt (ylläpitäjälle soittimessa ja sovelluksen ikkunatoistossa). Jellyfinin syyt
	// ryhmitellään ymmärrettäviksi (säiliö, kuva, ääni, tekstitys, laaturaja); alkuperäinen koodi näkyy pienellä.
	import { t } from '$lib/i18n';

	type Tapa = 'DirectPlay' | 'DirectStream' | 'Transcode';
	let {
		tapa,
		syyt = null,
		laatu = null
	}: {
		tapa: Tapa;
		syyt?: string[] | null;
		laatu?: { applied: string; remote: boolean; maxBitrate: number } | null;
	} = $props();

	let auki = $state(false);

	type Ryhma = 'sailio' | 'kuva' | 'aani' | 'tekstitys' | 'raja' | 'muu';
	function ryhma(s: string): Ryhma {
		if (s === 'ContainerBitrateExceedsLimit' || s === 'VideoBitrateNotSupported' || s === 'AudioBitrateNotSupported') return 'raja';
		if (s.startsWith('Container')) return 'sailio';
		if (s.startsWith('Subtitle')) return 'tekstitys';
		if (s.startsWith('Audio') || s === 'SecondaryAudioNotSupported' || s === 'UnknownAudioStreamInfo') return 'aani';
		if (s.startsWith('Video') || ['RefFramesNotSupported', 'AnamorphicVideoNotSupported', 'InterlacedVideoNotSupported', 'UnknownVideoStreamInfo'].includes(s))
			return 'kuva';
		return 'muu';
	}
	const ryhmat = $derived.by(() => {
		const m = new Map<Ryhma, string[]>();
		for (const s of syyt ?? []) m.set(ryhma(s), [...(m.get(ryhma(s)) ?? []), s]);
		return [...m.entries()];
	});
	const nimi = $derived(tapa === 'DirectPlay' ? t.player.direct : tapa === 'DirectStream' ? t.player.remux : t.player.transcode);
	const rajattu = $derived(!!laatu && laatu.applied !== 'original');
</script>

<span class="toistotapa" data-toistotapa={tapa}>
	<button type="button" class="nappi" aria-expanded={auki} onclick={() => (auki = !auki)}>{nimi}</button>
	{#if auki}
		<div class="paneeli" role="dialog" aria-label={t.player.tapaOtsikko} data-toistotapa-paneeli>
			<p class="otsikko">{t.player.tapaOtsikko}: {nimi}</p>
			<p>{t.player.tapaSelitys[tapa]}</p>
			{#if rajattu && laatu}
				<p data-laaturaja>{t.player.laaturaja(Math.round(laatu.maxBitrate / 1_000_000), laatu.remote)}</p>
			{/if}
			{#if ryhmat.length}
				<p class="otsikko">{t.player.syytOtsikko}</p>
				<ul>
					{#each ryhmat as [r, koodit] (r)}
						<li data-syy={r}>{t.player.syyt[r]} <span class="koodi">{koodit.join(', ')}</span></li>
					{/each}
				</ul>
			{/if}
		</div>
	{/if}
</span>

<style>
	.toistotapa {
		position: relative;
		display: inline-block;
	}
	.nappi {
		background: none;
		border: 0;
		padding: 0;
		color: inherit;
		font: inherit;
		text-decoration: underline dotted;
		text-underline-offset: 3px;
		cursor: pointer;
	}
	.paneeli {
		position: absolute;
		z-index: 20;
		top: calc(100% + 0.4rem);
		right: 0;
		width: min(22rem, 80vw);
		padding: 0.75rem 0.9rem;
		border-radius: 10px;
		background: rgb(16 18 24 / 0.94);
		color: #f2f2f2;
		box-shadow: 0 8px 28px rgb(0 0 0 / 0.45);
		font-size: 0.85rem;
		line-height: 1.4;
		text-align: left;
		white-space: normal;
	}
	.paneeli p {
		margin: 0 0 0.4rem;
	}
	.otsikko {
		font-weight: 600;
	}
	ul {
		margin: 0;
		padding-left: 1.1rem;
	}
	li {
		margin-bottom: 0.25rem;
	}
	.koodi {
		display: block;
		opacity: 0.65;
		font-size: 0.78rem;
		word-break: break-word;
	}
</style>
