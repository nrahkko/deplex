<script lang="ts">
	import { dateLocale } from '$lib/i18n';
	let {
		name,
		color,
		image = null,
		size = '3rem'
	}: { name: string; color: string; image?: string | null; size?: string } = $props();

	const initials = $derived(
		name
			.trim()
			.split(/\s+/)
			.slice(0, 2)
			.map((p) => p[0]?.toLocaleUpperCase(dateLocale) ?? '')
			.join('')
	);
	// Tumma vai vaalea teksti taustavärin kirkkauden mukaan.
	const ink = $derived.by(() => {
		const hex = color.replace('#', '');
		const r = parseInt(hex.slice(0, 2), 16);
		const g = parseInt(hex.slice(2, 4), 16);
		const b = parseInt(hex.slice(4, 6), 16);
		return (r * 299 + g * 587 + b * 114) / 1000 > 150 ? '#14110a' : '#f8fafc';
	});
	// Oma kuva nimikirjainten päällä; jos kuva ei lataudu, nimikirjaimet jäävät näkyviin.
	let failed = $state<string | null>(null);
	const shown = $derived(image && failed !== image ? image : null);
</script>

<span class="avatar" class:photo={shown} style:--c={color} style:--ink={ink} style:--size={size} aria-hidden="true"
	>{initials}{#if shown}<img src={shown} alt="" decoding="async" onerror={() => (failed = image)} />{/if}</span
>

<style>
	.avatar {
		position: relative;
		display: inline-grid;
		place-items: center;
		width: var(--size);
		height: var(--size);
		flex: none;
		overflow: hidden;
		border-radius: 50%;
		background:
			radial-gradient(120% 120% at 30% 20%, color-mix(in oklab, var(--c) 70%, white), var(--c) 55%, color-mix(in oklab, var(--c) 70%, black));
		color: var(--ink);
		font-weight: 650;
		font-size: calc(var(--size) * 0.38);
		letter-spacing: 0.02em;
		user-select: none;
	}

	img {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
