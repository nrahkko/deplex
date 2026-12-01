<script lang="ts">
	import KieliValinta from './KieliValinta.svelte';
	import { onMount, tick } from 'svelte';
	import { ApiError, get, post } from '$lib/api';
	import { t, timeOfDay } from '$lib/i18n';
	import { login, session } from '$lib/session.svelte';
	import type { Me, Profile } from '$lib/types';
	import Avatar from './Avatar.svelte';
	import Icon from './Icon.svelte';
	import PinPad from './PinPad.svelte';
	import { avaa, tuettu, tuore, valmisteleAvaus, type Avaus, type Vahvistus } from '$lib/avain';

	let profiles = $state<Profile[]>([]);
	let chosen = $state<Profile | null>(null);
	let error = $state('');
	let pageError = $state('');
	let lockedOwner = $state(false);
	let busy = $state(false);
	let dialog = $state<HTMLDialogElement>();
	let list = $state<HTMLUListElement>();
	// beta.58: pääsyavaimen haaste haetaan valmiiksi, kun PIN-ikkuna avautuu (Safari vaatii kutsun suoraan painalluksesta).
	let avaus = $state<Avaus | null>(null);
	const avainKay = tuettu();

	function valmistele(p: Profile): void {
		avaus = null;
		if (!avainKay || !p.hasPasskey) return;
		valmisteleAvaus(p.id)
			.then((a) => {
				if (chosen?.id === p.id) avaus = a;
			})
			.catch(() => (avaus = null));
	}

	async function avaaAvaimella(): Promise<void> {
		const p = chosen;
		if (!p) return;
		error = '';
		let a = avaus;
		avaus = null;
		try {
			if (!tuore(a)) a = await valmisteleAvaus(p.id);
			const v = await avaa(a!);
			if (!v) {
				valmistele(p);
				return;
			}
			await open(p, undefined, v);
		} catch {
			error = t.avain.failed;
		}
		if (chosen?.id === p.id && !avaus) valmistele(p);
	}

	async function load(): Promise<void> {
		try {
			const r = await get<{ profiles: Profile[] }>('/api/profiles');
			profiles = r.profiles;
		} catch {
			pageError = t.app.offline;
			return;
		}
		// Ensimmäinen kirjautuminen: vain pääprofiili ilman PIN-koodia, avataan suoraan.
		if (profiles.length === 1 && !profiles[0].hasPin) {
			open(profiles[0]);
			return;
		}
		await tick();
		list?.querySelector<HTMLButtonElement>('button:not([disabled])')?.focus();
	}

	onMount(load);

	async function open(p: Profile, pin?: string, avain?: Vahvistus): Promise<void> {
		busy = true;
		error = '';
		try {
			const me = await post<Me>('/api/session/profile', { profileId: p.id, pin, avain });
			chosen = null;
			dialog?.close();
			session.set(me);
		} catch (e) {
			const code = e instanceof ApiError ? e.code : 'error';
			if (code === 'pin_required') {
				chosen = p;
				dialog?.showModal();
			} else if (code === 'wrong_pin' && e instanceof ApiError) {
				error = t.pin.wrong(Number(e.data?.remaining ?? 0));
			} else if (code === 'locked' && e instanceof ApiError) {
				pageError = t.pin.locked(timeOfDay(String(e.data?.until ?? '')));
				lockedOwner = p.kind === 'owner';
				close();
				await load();
			} else if (code === 'reauth_required') {
				login('/', true);
			} else if (avain && code === 'forbidden') {
				error = t.avain.failed;
			} else {
				error = t.app.offline;
			}
		} finally {
			busy = false;
		}
	}

	function pick(p: Profile): void {
		pageError = '';
		error = '';
		lockedOwner = false;
		// beta.58: lukittu profiili aukeaa yhä pääsyavaimella (lukitus suojaa PIN-koodin arvailulta).
		if (p.locked && p.pinLockedUntil && !(avainKay && p.hasPasskey)) {
			pageError = t.pin.locked(timeOfDay(p.pinLockedUntil));
			lockedOwner = p.kind === 'owner';
			return;
		}
		if (p.hasPin) {
			chosen = p;
			valmistele(p);
			dialog?.showModal();
		} else {
			open(p);
		}
	}

	function close(): void {
		chosen = null;
		error = '';
		if (dialog?.open) dialog.close();
	}
</script>

<main class="picker">
	<!-- beta.29: kielivalikko profiilivalinnassa (päätös 1.11.2026). -->
	<div class="kieli"><KieliValinta compact /></div>
	<h1 class="title-font">{t.picker.title}</h1>
	<ul bind:this={list}>
		{#each profiles as p (p.id)}
			<li>
				<button type="button" onclick={() => pick(p)} disabled={busy}>
					<span class="ring"><Avatar name={p.name} color={p.avatarColor} image={p.avatar} size="clamp(5.2rem, 3rem + 6vw, 8.5rem)" /></span>
					<span class="name">{p.name}</span>
					<span class="kind">
						{#if p.locked && p.pinLockedUntil}
							<Icon name="lock" size="0.9em" />{t.picker.lockedUntil(timeOfDay(p.pinLockedUntil))}
						{:else if p.kind === 'owner'}
							<Icon name="lock" size="0.9em" />{t.picker.owner}
						{:else if p.kind === 'child'}
							{t.picker.child}
						{:else if p.hasPin}
							<Icon name="lock" size="0.9em" />{t.picker.withPin}
						{/if}
					</span>
				</button>
			</li>
		{/each}
	</ul>
	{#if pageError}
		<div class="page-error">
			<p class="notice error" role="alert">{pageError}</p>
			{#if lockedOwner}
				<button type="button" class="btn quiet" onclick={() => login('/?pinreset=1', true)}>{t.pin.forgot}</button>
			{/if}
		</div>
	{/if}
</main>

<dialog bind:this={dialog} onclose={() => ((chosen = null), (avaus = null))} aria-label={t.pin.enter}>
	{#if chosen}
		{#if avainKay && chosen.hasPasskey}
			<p class="avain">
				<button type="button" class="btn primary" data-avaa-avaimella disabled={busy} onclick={avaaAvaimella}>
					<Icon name="lock" size="1em" />{t.avain.unlock}
				</button>
			</p>
		{/if}
		<PinPad
			title={chosen.kind === 'owner' ? t.pin.enter : t.pin.enterFor(chosen.name)}
			{error}
			{busy}
			onsubmit={(pin) => chosen && open(chosen, pin)}
			oncancel={close}
		/>
		{#if chosen.kind === 'owner'}
			<p class="forgot">
				<button type="button" class="btn quiet" onclick={() => login('/?pinreset=1', true)}>{t.pin.forgot}</button>
			</p>
		{/if}
	{/if}
</dialog>

<style>
	.kieli {
		position: absolute;
		top: 1rem;
		right: var(--gutter);
	}

	.picker {
		position: relative;
		min-height: 100vh;
		min-height: 100dvh;
		display: grid;
		align-content: center;
		justify-items: center;
		gap: 3rem;
		padding: 3rem var(--gutter);
		background: radial-gradient(60% 40% at 50% 100%, var(--sun-soft), transparent 70%);
	}

	h1 {
		font-size: clamp(2rem, 1.4rem + 2.6vw, 3.4rem);
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: clamp(1.4rem, 3vw, 3.4rem);
	}

	li button {
		display: grid;
		justify-items: center;
		gap: 0.55rem;
		border: 0;
		background: none;
		cursor: pointer;
		border-radius: 12px;
		padding: 0.6rem;
	}

	.ring {
		display: grid;
		border-radius: 50%;
		padding: 4px;
		border: 2px solid transparent;
		transition: border-color 0.15s var(--ease), transform 0.15s var(--ease);
	}

	li button:hover .ring,
	li button:focus-visible .ring {
		border-color: var(--sun);
		transform: translateY(-2px);
	}

	li button:focus-visible {
		outline: none;
	}

	.name {
		font-size: var(--fs-l);
		font-weight: 600;
	}

	.kind {
		display: inline-flex;
		align-items: center;
		gap: 0.35rem;
		min-height: 1.4em;
		color: var(--frost);
		font-size: var(--fs-s);
	}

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

	.page-error {
		display: grid;
		justify-items: center;
		gap: 0.6rem;
		max-width: 32rem;
		text-align: center;
	}

	.avain {
		display: flex;
		justify-content: center;
		margin: 0 0 1.2rem;
	}

	.avain .btn {
		display: inline-flex;
		align-items: center;
		gap: 0.5em;
	}
</style>
