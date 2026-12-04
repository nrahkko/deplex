<script lang="ts" module>
	export type Tila = 'avaa' | 'aseta' | 'vaihda' | 'poista' | 'unohtui';
</script>

<script lang="ts">
	import { ApiError, post } from '$lib/api';
	import { t, timeOfDay } from '$lib/i18n';
	import { login } from '$lib/session.svelte';
	import PinPad from './PinPad.svelte';

	// beta.31 (päätös 2.11.2026): yksityisten kanavien PIN-koodi. Avaus (kaikki tilin aikuiset
	// profiilit) sekä asetus, vaihto ja poisto (pääprofiili). Unohtunut PIN: uusi kirjautuminen,
	// jonka jälkeen uuden PIN-koodin voi asettaa ilman vanhaa (`unohtui`).

	let {
		ondone,
		paluu = '/tv?nakyma=omat&yksityinenpin=1',
		unohtui = true,
		rajapinta = '/api/livetv/omat/yksityisyys'
	}: {
		/** Onnistui: vastaus (avaus: `{unlocked, until}`, muut: omien kanavien tila). */
		ondone: (tila: Tila, vastaus: unknown) => void;
		/** Minne uusi kirjautuminen palaa (unohtunut PIN). */
		paluu?: string;
		/** Näytetäänkö "Unohditko PIN-koodin?" (vain pääprofiili voi asettaa uuden). */
		unohtui?: boolean;
		/** 0.9.0: yksityiset kirjastot käyttävät samaa PIN-koodia omien reittiensä kautta (`/api/yksityinen`). */
		rajapinta?: string;
	} = $props();

	let dialog = $state<HTMLDialogElement>();
	let tila = $state<Tila | null>(null);
	let vaihe = $state<'nykyinen' | 'uusi' | 'toisto'>('uusi');
	let nykyinen = $state<string | null>(null);
	let uusi = $state<string | null>(null);
	let error = $state('');
	let busy = $state(false);
	let reauth = $state(false);

	export function open(t0: Tila): void {
		tila = t0;
		vaihe = t0 === 'vaihda' || t0 === 'poista' || t0 === 'avaa' ? 'nykyinen' : 'uusi';
		nykyinen = uusi = null;
		error = '';
		reauth = false;
		dialog?.showModal();
	}

	function close(): void {
		tila = null;
		if (dialog?.open) dialog.close();
	}

	const otsikko = $derived.by(() => {
		if (tila === 'avaa') return t.yksityinen.unlockTitle;
		if (tila === 'poista') return t.yksityinen.removeTitle;
		if (vaihe === 'nykyinen') return t.yksityinen.current;
		if (vaihe === 'toisto') return t.pin.again;
		if (tila === 'unohtui') return t.yksityinen.resetTitle;
		return tila === 'vaihda' ? t.yksityinen.newPin : t.yksityinen.setTitle;
	});

	const viesti = $derived(
		tila === 'avaa' ? t.yksityinen.unlockBody : tila === 'poista' ? t.yksityinen.removeBody : vaihe === 'uusi' ? t.yksityinen.setBody : ''
	);

	function virhe(e: unknown): void {
		if (e instanceof ApiError && e.code === 'wrong_pin') {
			error = t.pin.wrong(Number(e.data?.remaining ?? 0));
			if (tila === 'vaihda') vaihe = 'nykyinen';
		} else if (e instanceof ApiError && e.code === 'locked') {
			error = t.yksityinen.locked(timeOfDay(String(e.data?.until ?? '')));
		} else if (e instanceof ApiError && e.code === 'pin_required' && tila === 'unohtui') {
			// Uusi kirjautuminen on vanhentunut: pyydetään uudelleen.
			reauth = true;
		} else if (e instanceof ApiError && e.data && typeof e.data.message === 'string') {
			error = e.data.message;
		} else {
			error = t.omat.failed;
		}
	}

	async function laheta(polku: string, body: Record<string, string>): Promise<void> {
		busy = true;
		try {
			const vastaus = await post(polku, body);
			const valmis = tila!;
			close();
			ondone(valmis, vastaus);
		} catch (e) {
			nykyinen = uusi = null;
			if (tila !== 'avaa' && tila !== 'poista') vaihe = tila === 'vaihda' ? 'nykyinen' : 'uusi';
			virhe(e);
		} finally {
			busy = false;
		}
	}

	function submit(pin: string): void {
		error = '';
		if (tila === 'avaa') {
			laheta(`${rajapinta}/avaa`, { pin });
		} else if (tila === 'poista') {
			laheta(`${rajapinta}/pin/poista`, { nykyinen: pin });
		} else if (vaihe === 'nykyinen') {
			// Vaihto: nykyinen PIN tarkistetaan heti (avaus), ettei uutta syötetä turhaan kahdesti.
			busy = true;
			post(`${rajapinta}/avaa`, { pin })
				.then(() => {
					nykyinen = pin;
					vaihe = 'uusi';
				})
				.catch(virhe)
				.finally(() => (busy = false));
		} else if (vaihe === 'uusi') {
			uusi = pin;
			vaihe = 'toisto';
		} else if (pin !== uusi) {
			error = t.pin.mismatch;
			uusi = null;
			vaihe = 'uusi';
		} else {
			const body: Record<string, string> = { pin };
			if (nykyinen) body.nykyinen = nykyinen;
			laheta(`${rajapinta}/pin`, body);
		}
	}
</script>

<dialog bind:this={dialog} onclose={() => (tila = null)} aria-label={t.yksityinen.title} data-yksityinen-pin={tila}>
	{#if tila}
		{#if reauth}
			<div class="reauth">
				<p>{t.yksityinen.forgotHelp}</p>
				<button class="btn primary" type="button" onclick={() => login(paluu, true)}>{t.pin.reauthButton}</button>
				<button class="btn quiet" type="button" onclick={close}>{t.pin.cancel}</button>
			</div>
		{:else}
			{#key `${tila}-${vaihe}`}
				<PinPad title={otsikko} message={viesti} {error} {busy} onsubmit={submit} oncancel={close} />
			{/key}
			{#if unohtui && (tila === 'avaa' || tila === 'vaihda' || tila === 'poista')}
				<p class="forgot">
					<button type="button" class="btn quiet" onclick={() => (reauth = true)} data-yksityinen-unohtui>{t.yksityinen.forgot}</button>
				</p>
			{/if}
		{/if}
	{/if}
</dialog>

<style>
	dialog {
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 2rem 2.2rem 1.4rem;
		box-shadow: var(--shadow);
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}

	.forgot {
		text-align: center;
		margin-top: 0.4rem;
	}

	.reauth {
		display: grid;
		gap: 0.8rem;
		max-width: 22rem;
		text-align: center;
	}
</style>
