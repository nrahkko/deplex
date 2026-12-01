<script lang="ts">
	// beta.58 (päätös 10.11.2026, valinta B): oman profiilin pääsyavaimet (Face ID, Touch ID, sormenjälki).
	// Lisäys vaatii tuoreen PIN-koodin; haaste haetaan valmiiksi, jotta painallus kutsuu suoraan laitteen biometriaa
	// (Safari ei salli verkkopyyntöä painalluksen ja `navigator.credentials.create`:n välissä).
	import { onDestroy, onMount } from 'svelte';
	import { ApiError } from '$lib/api';
	import { dateLocale, t } from '$lib/i18n';
	import { lisaa, lista, poista, tuettu, tuore, valmisteleLisays, type AvainTieto, type Lisays } from '$lib/avain';
	import { session } from '$lib/session.svelte';
	import PinDialog from './PinDialog.svelte';

	let { profileId, onnotice }: { profileId: string; onnotice: (text: string) => void } = $props();

	const kay = tuettu();
	let avaimet = $state<AvainTieto[]>([]);
	let valmis = $state<Lisays | null>(null);
	let busy = $state(false);
	let virhe = $state('');
	let pinKysely = $state<null | (() => void)>(null);
	let ajastin: ReturnType<typeof setInterval> | undefined;

	async function lataa(): Promise<void> {
		try {
			avaimet = await lista(profileId);
		} catch {
			avaimet = [];
		}
	}

	function valmistele(): void {
		if (!kay || !session.me?.pinFresh) return;
		valmisteleLisays(profileId)
			.then((l) => (valmis = l))
			.catch(() => (valmis = null));
	}

	onMount(() => {
		lataa();
		valmistele();
		// Haaste vanhenee ytimessä 2 minuutissa: uusi 90 s välein, kun PIN on tuore.
		ajastin = setInterval(() => {
			if (!tuore(valmis)) valmistele();
		}, 90_000);
	});
	onDestroy(() => clearInterval(ajastin));

	function pvm(s: string | null): string {
		return s ? new Date(s).toLocaleDateString(dateLocale, { day: 'numeric', month: 'numeric', year: 'numeric' }) : '';
	}

	async function lisays(): Promise<void> {
		virhe = '';
		if (!session.me?.pinFresh) {
			// PIN ensin; sen jälkeen haaste valmiiksi ja käyttäjä painaa uudelleen (Safarin vaatimus).
			pinKysely = () => valmistele();
			return;
		}
		busy = true;
		let l = valmis;
		valmis = null;
		try {
			if (!tuore(l)) l = await valmisteleLisays(profileId);
			const r = await lisaa(profileId, l!);
			if (r) {
				onnotice(t.avain.added);
				await lataa();
			}
		} catch (e) {
			if (e instanceof ApiError && e.code === 'pin_required') pinKysely = () => valmistele();
			else if (e instanceof DOMException && e.name === 'InvalidStateError') virhe = t.avain.exists;
			else if (e instanceof ApiError && e.status === 409) virhe = t.avain.exists;
			else virhe = t.avain.error;
		} finally {
			busy = false;
			valmistele();
		}
	}

	async function poistaAvain(a: AvainTieto): Promise<void> {
		virhe = '';
		busy = true;
		try {
			await poista(profileId, a.id);
			onnotice(t.avain.removed);
			await lataa();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'pin_required') pinKysely = () => poistaAvain(a);
			else virhe = t.avain.error;
		} finally {
			busy = false;
		}
	}

	function pinValmis(): void {
		const jatko = pinKysely;
		pinKysely = null;
		jatko?.();
	}
</script>

<div class="avainosa" data-avaimet>
	<h2>{t.avain.title}</h2>
	<p class="muted small">{t.avain.hint}</p>
	{#if !kay}
		<p class="muted small">{t.avain.unsupported}</p>
	{:else}
		{#if avaimet.length}
			<ul class="avaimet">
				{#each avaimet as a (a.id)}
					<li data-avain={a.id}>
						<span>
							<strong>{a.nimi}</strong>
							<span class="muted small">· {pvm(a.luotu)} · {a.kaytetty ? `${t.avain.used} ${pvm(a.kaytetty)}` : t.avain.never}</span>
						</span>
						<button type="button" class="btn quiet" disabled={busy} onclick={() => poistaAvain(a)}>{t.avain.remove}</button>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="muted small">{t.avain.none}</p>
		{/if}
		<button type="button" class="btn" data-lisaa-avain disabled={busy} onclick={lisays}>{t.avain.add}</button>
		{#if virhe}<p class="notice error" role="alert">{virhe}</p>{/if}
	{/if}
</div>

{#if pinKysely}
	<PinDialog message={t.avain.verify} ondone={pinValmis} oncancel={() => (pinKysely = null)} />
{/if}

<style>
	.avainosa {
		display: grid;
		gap: 0.8rem;
		justify-items: start;
	}

	h2 {
		font-size: var(--fs-l);
	}

	.avaimet {
		list-style: none;
		padding: 0;
		margin: 0.4rem 0 0.8rem;
		display: grid;
		gap: 0.4rem;
	}

	.avaimet li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
	}
</style>
