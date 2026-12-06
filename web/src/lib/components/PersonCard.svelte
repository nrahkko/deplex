<script lang="ts">
	import { sized } from '$lib/api';

	// 1.2: henkilö (haku): pyöreä kuva, ilman kuvaa nimen alkukirjaimet. Linkki henkilösivulle.
	let { id, name, image, fill = false }: { id: string; name: string; image: string | null; fill?: boolean } = $props();

	const src = $derived(sized(image, 240));
	const initials = $derived(
		name
			.split(/\s+/)
			.filter(Boolean)
			.slice(0, 2)
			.map((w) => w[0]?.toLocaleUpperCase('fi'))
			.join('')
	);
	let failed = $state(false);
	let loaded = $state(false);
</script>

<a class="person" class:fill href={`/henkilo/${id}`} data-sveltekit-preload-data="tap" data-henkilo-kortti={id}>
	<span class="art">
		{#if src && !failed}
			<img {src} alt="" loading="lazy" decoding="async" class:loaded onload={() => (loaded = true)} onerror={() => (failed = true)} />
		{:else}
			<span class="initials title-font" aria-hidden="true">{initials}</span>
		{/if}
	</span>
	<span class="name">{name}</span>
</a>

<style>
	.person {
		display: grid;
		justify-items: center;
		align-content: start;
		gap: 0.6rem;
		width: clamp(6.6rem, 5rem + 5vw, 10.5rem);
		flex: none;
		text-align: center;
		border-radius: var(--radius);
	}

	.person.fill {
		width: auto;
	}

	.art {
		position: relative;
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: 1;
		border-radius: 50%;
		overflow: hidden;
		background: linear-gradient(160deg, var(--night-3), var(--night-1));
		box-shadow: var(--shadow);
		transition: transform 0.18s var(--ease);
	}

	.person:hover .art,
	.person:focus-visible .art {
		transform: scale(1.04);
	}

	img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		opacity: 0;
		transition: opacity 0.25s var(--ease);
	}

	img.loaded {
		opacity: 1;
	}

	.initials {
		font-size: clamp(1.4rem, 1rem + 1.5vw, 2.2rem);
		color: var(--frost);
	}

	.name {
		font-size: 0.95rem;
		line-height: 1.25;
	}
</style>
