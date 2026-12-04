<script lang="ts">
	import { yksityinen } from '$lib/yksityinen.svelte';
	import { tick } from 'svelte';
	import { page } from '$app/state';
	import { ApiError, post } from '$lib/api';
	import { bugReport, CATEGORY_SETS, IDEA_TOPICS } from '$lib/bugreport.svelte';
	import { ti } from '$lib/i18n/idea';
	import { deviceInfo, recent } from '$lib/diagnostics';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import Icon from './Icon.svelte';

	// Vikailmoitus (beta.12): sama lomake käyttäjävalikosta ja soittimista. Asettelussa kerran;
	// avataan `bugReport.open(...)`-kutsulla.
	// beta.13: valmiit valinnat avauspaikan mukaan; valinta riittää ilman tekstiä.

	const MAX = 2000;

	let dialog = $state<HTMLDialogElement>();
	let field = $state<HTMLTextAreaElement>();
	let message = $state('');
	let category = $state<string | null>(null);
	let chips = $state<HTMLDivElement>();
	let attach = $state(true);
	let busy = $state(false);
	let error = $state('');
	let sent = $state(false);
	let preview = $state('');

	const length = $derived(message.trim().length);
	const idea = $derived(bugReport.kind === 'idea');
	const options = $derived(idea ? IDEA_TOPICS : (CATEGORY_SETS[bugReport.source] ?? CATEGORY_SETS.valikko));
	const label = (code: string) => (idea ? (ti.topics[code] ?? code) : (t.bug.categories[code] ?? code));

	$effect(() => {
		if (bugReport.isOpen) prepare();
	});

	async function prepare(): Promise<void> {
		message = '';
		category = null;
		attach = true;
		error = '';
		sent = false;
		busy = false;
		preview = '';
		await tick();
		if (dialog && !dialog.open) dialog.showModal();
		// Ensin valinta: televisiossa ja kaukosäätimellä kirjoittaminen on hankalaa.
		chips?.querySelector<HTMLButtonElement>('[role=radio]')?.focus();
	}

	/** Tekniset tiedot lähetyshetkellä. Ei kyselyparametreja, ei lomakkeiden sisältöä. */
	function context(): Record<string, unknown> {
		const tz = (() => {
			try {
				return Intl.DateTimeFormat().resolvedOptions().timeZone;
			} catch {
				return undefined;
			}
		})();
		return {
			lahde: bugReport.source,
			versio: session.version || undefined,
			reitti: page.route.id ?? undefined,
			naytto: `${window.innerWidth}×${window.innerHeight} @${window.devicePixelRatio || 1}`,
			kieli: navigator.language,
			verkossa: navigator.onLine,
			aikavyohyke: tz,
			teema: session.me?.profile?.theme,
			// beta.45: ulkoasu (korostus, pohja, koko, tiheys) ja toteutunut sävy, jos ilmoitus koskee luettavuutta.
			ulkoasu: session.me?.profile?.appearance ? { ...session.me.profile.appearance, savy: document.documentElement.dataset.savy } : undefined,
			profiilityyppi: session.me?.profile?.kind,
			istunto: session.me?.kind ?? 'selain',
			laite: deviceInfo(),
			soitin: bugReport.snapshot ?? undefined,
			tapahtumat: recent()
		};
	}

	function showPreview(): void {
		preview = JSON.stringify(
			{ category: category ?? undefined, page: location.pathname, itemId: bugReport.itemId ?? undefined, context: context() },
			null,
			2
		);
	}

	async function submit(e: SubmitEvent): Promise<void> {
		e.preventDefault();
		if (busy) return;
		if (idea && !length) {
			error = ti.empty;
			field?.focus();
			return;
		}
		if (!length && !category) {
			error = t.bug.emptyOrPick;
			chips?.querySelector<HTMLButtonElement>('[tabindex="0"]')?.focus();
			return;
		}
		busy = true;
		error = '';
		const body: Record<string, unknown> = idea ? { kind: 'idea' } : {};
		if (length) body.message = message;
		if (category) body.category = category;
		// 0.9.0: yksityisestä näkymästä ei liitetä sivua, kohdetta eikä toiston tietoja (ylläpito näkisi ne).
		if (attach && !idea && !yksityinen.paalla) {
			body.page = location.pathname;
			if (bugReport.itemId) body.itemId = bugReport.itemId;
			body.context = context();
		}
		try {
			await post('/api/ilmoitukset', body);
			sent = true;
			await tick();
			dialog?.querySelector<HTMLButtonElement>('[data-autofocus]')?.focus();
		} catch (err) {
			error = err instanceof ApiError && err.code === 'too_many' ? t.bug.tooMany : t.bug.failed;
		} finally {
			busy = false;
		}
	}

	function close(): void {
		dialog?.close();
	}

	function pick(code: string): void {
		category = category === code ? null : code;
		if (category) error = '';
	}

	/** Valintojen välillä nuolilla (radioryhmän malli); valinta tehdään Enterillä tai välilyönnillä. */
	function chipKeys(e: KeyboardEvent): void {
		const list = Array.from(chips?.querySelectorAll<HTMLButtonElement>('[role=radio]') ?? []);
		const i = list.indexOf(document.activeElement as HTMLButtonElement);
		if (i < 0) return;
		const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
		const to = e.key === 'Home' ? 0 : e.key === 'End' ? list.length - 1 : step ? (i + step + list.length) % list.length : -1;
		if (to < 0) return;
		e.preventDefault();
		list[to].focus();
	}

	function onClosed(): void {
		bugReport.close();
	}

	function onKey(e: KeyboardEvent): void {
		// Kaukosäätimen paluupainike sulkee lomakkeen; tekstikentässä askelpalautin kirjoittaa.
		if (e.key === 'GoBack' || e.key === 'BrowserBack') {
			e.preventDefault();
			close();
		}
		e.stopPropagation();
	}
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} onclose={onClosed} onkeydown={onKey} aria-labelledby="vika-otsikko">
	{#if sent}
		<div class="done" role="status">
			<span class="badge" aria-hidden="true"><Icon name="check" size="1.6em" /></span>
			<h2 id="vika-otsikko">{idea ? ti.thanks : t.bug.thanks}</h2>
			<p class="muted">{idea ? ti.thanksNote : t.bug.thanksNote}</p>
			<button class="btn primary" type="button" onclick={close} data-autofocus>{t.bug.close}</button>
		</div>
	{:else}
		<form onsubmit={submit} novalidate data-lomake={bugReport.kind}>
			<header>
				<span class="badge" aria-hidden="true"><Icon name={idea ? 'idea' : 'bug'} size="1.5em" /></span>
				<h2 id="vika-otsikko">{idea ? ti.title : t.bug.title}</h2>
			</header>
			<p class="muted intro">{idea ? ti.intro : t.bug.intro}</p>

			<div class="pick">
				<span class="pick-title" id="vika-valinta">{idea ? ti.topic : t.bug.pick}</span>
				<!-- svelte-ignore a11y_interactive_supports_focus -->
				<div class="chips" role="radiogroup" aria-labelledby="vika-valinta" bind:this={chips} onkeydown={chipKeys}>
					{#each options as code, i (code)}
						<button
							type="button"
							class="chip"
							role="radio"
							data-valinta={code}
							aria-checked={category === code}
							tabindex={(category ? category === code : i === 0) ? 0 : -1}
							onclick={() => pick(code)}>{label(code)}</button
						>
					{/each}
				</div>
				{#if !idea}<p class="hint" aria-live="polite">{category ? (t.bug.categoryHints[category] ?? '') : t.bug.pickHint}</p>{/if}
			</div>

			<label class="field">
				<span>{idea ? ti.label : category ? t.bug.more : t.bug.label}</span>
				<textarea
					class="input"
					bind:this={field}
					bind:value={message}
					maxlength={MAX}
					rows="5"
					placeholder={idea ? ti.placeholder : t.bug.placeholder}
					aria-describedby="vika-laskuri"
					aria-invalid={!!error && !length && !category}
				></textarea>
			</label>
			<p class="counter" id="vika-laskuri" aria-live="off">{t.bug.counter(message.length, MAX)}</p>

			{#if !idea}
			<div class="attach">
				<label class="choice">
					<input type="checkbox" bind:checked={attach} />
					<span>{t.bug.attach}</span>
				</label>
				<p class="hint">{t.bug.attachHint}</p>
				{#if attach}
					<details ontoggle={(e) => (e.currentTarget as HTMLDetailsElement).open && showPreview()}>
						<summary>{t.bug.attachShow}</summary>
						<pre>{preview}</pre>
					</details>
				{/if}
			</div>
			{/if}

			{#if error}<p class="notice error" role="alert">{error}</p>{/if}

			<div class="actions">
				<button class="btn quiet" type="button" onclick={close}>{t.bug.cancel}</button>
				<button class="btn primary" type="submit" disabled={busy}>{busy ? t.bug.sending : idea ? ti.send : t.bug.send}</button>
			</div>
		</form>
	{/if}
</dialog>

<style>
	dialog {
		width: min(34rem, calc(100vw - 2rem));
		max-height: calc(100dvh - 2rem);
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--night-1);
		color: var(--snow);
		padding: 0;
		box-shadow: var(--shadow);
	}

	dialog::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(6px);
	}

	form,
	.done {
		display: grid;
		gap: 1rem;
		padding: 1.6rem 1.7rem 1.4rem;
	}

	.done {
		justify-items: start;
	}

	header {
		display: flex;
		align-items: center;
		gap: 0.85rem;
	}

	h2 {
		font-size: var(--fs-xl);
		line-height: 1.2;
	}

	.badge {
		display: grid;
		place-items: center;
		width: 2.8rem;
		height: 2.8rem;
		flex: none;
		border-radius: 50%;
		background: color-mix(in oklab, var(--sun) 18%, transparent);
		color: var(--sun);
	}

	.intro {
		margin-top: -0.2rem;
	}

	.pick {
		display: grid;
		gap: 0.55rem;
	}

	.pick-title {
		font-size: var(--fs-s, 0.95rem);
		color: var(--frost);
	}

	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 0.45rem;
	}

	.chip {
		border: 1px solid var(--line);
		background: transparent;
		color: var(--snow);
		padding: 0.4rem 0.85rem;
		border-radius: 999px;
		font: inherit;
		font-size: 0.92rem;
		cursor: pointer;
		line-height: 1.25;
	}

	.chip:hover {
		border-color: var(--frost);
	}

	.chip[aria-checked='true'] {
		background: color-mix(in oklab, var(--sun) 22%, transparent);
		border-color: var(--sun);
		font-weight: 600;
	}

	.chip:focus-visible {
		outline: 2px solid var(--sun);
		outline-offset: 2px;
	}

	textarea {
		font: inherit;
		color: inherit;
		resize: vertical;
		min-height: 7.5rem;
		line-height: 1.45;
	}

	textarea::placeholder {
		color: color-mix(in oklab, var(--frost) 75%, transparent);
	}

	.counter {
		margin-top: -0.6rem;
		justify-self: end;
		font-size: var(--fs-xs);
		color: var(--frost);
		font-variant-numeric: tabular-nums;
	}

	.attach {
		display: grid;
		gap: 0.35rem;
	}

	.choice {
		display: inline-flex;
		align-items: center;
		gap: 0.6rem;
		min-height: 2.4rem;
		cursor: pointer;
		justify-self: start;
	}

	.choice input {
		width: 1.2rem;
		height: 1.2rem;
		accent-color: var(--sun);
	}

	.hint {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	details {
		font-size: var(--fs-s);
	}

	summary {
		cursor: pointer;
		color: var(--frost);
		padding: 0.3rem 0;
		width: fit-content;
	}

	summary:hover {
		color: var(--snow);
	}

	pre {
		max-height: 14rem;
		overflow: auto;
		margin-top: 0.4rem;
		padding: 0.7rem 0.8rem;
		border-radius: 8px;
		border: 1px solid var(--line);
		background: var(--night-0);
		font-size: var(--fs-xs);
		white-space: pre-wrap;
		word-break: break-word;
	}

	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 0.6rem;
		margin-top: 0.3rem;
	}

	@media (max-width: 480px) {
		form,
		.done {
			padding: 1.3rem 1.1rem 1.1rem;
		}
		.actions .btn {
			flex: 1;
		}
	}
</style>
