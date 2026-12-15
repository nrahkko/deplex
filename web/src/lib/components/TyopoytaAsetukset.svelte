<script lang="ts">
	// 0.40.0: työpöytäsovelluksen (Linux) omat asetukset: ilmoitukset ja sulkeminen ilmoitusalueelle. Asetukset ovat
	// sovelluksessa (laitekohtaiset), eivät palvelimella.
	import { onMount } from 'svelte';
	import { t } from '$lib/i18n';
	import { asetaTyopoytaAsetukset, sovellusToiminto, tyopoyta, tyopoytaAsetukset, type TyopoytaAsetukset } from '$lib/tyopoyta';

	let { onnotice }: { onnotice: (text: string) => void } = $props();
	let a = $state<TyopoytaAsetukset | null>(null);

	onMount(async () => {
		a = await tyopoytaAsetukset();
	});

	async function aseta(muutos: Partial<TyopoytaAsetukset>): Promise<void> {
		if (!a) return;
		const uusi = await asetaTyopoytaAsetukset({ ...a, ...muutos });
		if (uusi) {
			a = uusi;
			onnotice(t.soitin.saved);
		}
	}
</script>

{#if a}
	<fieldset data-tyopoyta-jarjestelma>
		<legend>{t.tyopoytaIlmoitus.otsikko}</legend>
		<label class="check">
			<input type="checkbox" checked={a.ilmoitukset} data-tyopoyta-ilmoitukset
				onchange={(e) => aseta({ ilmoitukset: (e.currentTarget as HTMLInputElement).checked })} />
			<span>{t.tyopoytaIlmoitus.ilmoitukset}</span>
		</label>
		<label class="check">
			<input type="checkbox" checked={a.taustalle} disabled={!a.ilmoitusalue} data-tyopoyta-taustalle
				onchange={(e) => aseta({ taustalle: (e.currentTarget as HTMLInputElement).checked })} />
			<span>{t.tyopoytaIlmoitus.taustalle}</span>
		</label>
		<p class="muted small">{a.ilmoitusalue ? t.tyopoytaIlmoitus.taustalleVihje : t.tyopoytaIlmoitus.eiAluetta}</p>
		<p class="muted small">{t.tyopoytaIlmoitus.media}</p>
		{#if tyopoyta()?.valikko === false}
			<div class="napit" data-tyopoyta-toiminnot>
				<button class="btn small" type="button" onclick={() => sovellusToiminto('vaihda')} data-toiminto="vaihda">{t.tyopoytaIlmoitus.vaihda}</button>
				<button class="btn small" type="button" onclick={() => sovellusToiminto('lataukset')} data-toiminto="lataukset">{t.tyopoytaIlmoitus.lataukset}</button>
				<button class="btn small" type="button" onclick={() => sovellusToiminto('tv')} data-toiminto="tv">{t.tyopoytaIlmoitus.tv}</button>
			</div>
			<p class="muted small">{t.tyopoytaIlmoitus.nappaimet}</p>
		{/if}
	</fieldset>
{/if}

<style>
	fieldset {
		display: grid;
		gap: 0.5rem;
		min-width: 0;
	}

	.check {
		display: flex;
		align-items: flex-start;
		gap: 0.6rem;
		cursor: pointer;
	}

	.check input:disabled + span {
		opacity: 0.6;
	}

	p {
		margin: 0;
	}

	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}
</style>
