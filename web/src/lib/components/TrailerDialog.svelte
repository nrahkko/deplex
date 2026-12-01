<script lang="ts">
	import { tick } from 'svelte';
	import { t } from '$lib/i18n';
	import type { Trailer } from '$lib/types';
	import Icon from './Icon.svelte';

	// beta.18: traileri YouTuben evästeettömästä upotuksesta. Upotus ladataan vasta, kun
	// käyttäjä avaa trailerin, ja poistetaan sulkiessa (toisto loppuu).

	let { trailer, title }: { trailer: Trailer; title: string } = $props();

	let dialog = $state<HTMLDialogElement>();
	let open = $state(false);

	const src = $derived(
		`https://www.youtube-nocookie.com/embed/${encodeURIComponent(trailer.youtubeId)}?autoplay=1&rel=0&modestbranding=1&hl=fi&cc_lang_pref=fi`
	);

	export async function show(): Promise<void> {
		open = true;
		dialog?.showModal();
		await tick();
		dialog?.querySelector<HTMLElement>('[data-autofocus]')?.focus();
	}

	function close(): void {
		open = false;
		dialog?.close();
	}
</script>

<dialog class="trailer" bind:this={dialog} aria-label={t.item.trailerTitle(title)} oncancel={() => (open = false)} onclose={() => (open = false)} data-trailer-dialog>
	<header>
		<h2>{t.item.trailerTitle(title)}</h2>
		<button class="icon" type="button" onclick={close} aria-label={t.item.closeTrailer} data-autofocus>
			<Icon name="close" />
		</button>
	</header>
	<div class="frame">
		{#if open}
			<iframe
				{src}
				title={t.item.trailerTitle(title)}
				allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
				allowfullscreen
				referrerpolicy="strict-origin-when-cross-origin"
				sandbox="allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox"
				data-trailer-frame
			></iframe>
		{/if}
	</div>
</dialog>

<style>
	.trailer {
		width: min(72rem, calc(100vw - 2rem));
		padding: 1rem 1.2rem 1.2rem;
		border: 1px solid var(--line);
		border-radius: 14px;
		background: var(--night-1);
		color: var(--snow);
		box-shadow: var(--shadow);
	}

	.trailer::backdrop {
		background: var(--scrim);
		backdrop-filter: blur(3px);
	}

	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 1rem;
		margin-bottom: 0.8rem;
	}

	h2 {
		font-size: var(--fs-l);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.icon {
		flex: none;
		display: grid;
		place-items: center;
		width: 2.6rem;
		height: 2.6rem;
		border-radius: 50%;
		border: 1px solid var(--line);
		background: transparent;
		color: var(--snow);
		cursor: pointer;
	}

	.icon:hover,
	.icon:focus-visible {
		border-color: var(--sun);
	}

	.frame {
		aspect-ratio: 16 / 9;
		background: #000;
		border-radius: 8px;
		overflow: hidden;
	}

	iframe {
		width: 100%;
		height: 100%;
		border: 0;
		display: block;
	}
</style>
