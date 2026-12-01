<script lang="ts">
	import { t } from '$lib/i18n';
	let { rating }: { rating: string | null } = $props();
	// Näytetään luokitus sellaisenaan (FI: S, K-7, K-12…; muut maat omillaan).
	const label = $derived(rating ? rating.replace(/^FI-/, '') : null);
</script>

{#if label}
	<span class="rating" title={label}>{label}</span>
{:else}
	<span class="rating none" title={t.item.unrated}>–</span>
{/if}

<style>
	.rating {
		display: inline-flex;
		align-items: center;
		min-width: 2rem;
		justify-content: center;
		padding: 0.05rem 0.45rem;
		border: 1px solid color-mix(in oklab, var(--frost) 70%, transparent);
		border-radius: 4px;
		color: var(--snow);
		font-size: var(--fs-xs);
		font-weight: 650;
		line-height: 1.5;
		letter-spacing: 0.02em;
		font-variant-numeric: tabular-nums;
	}

	.none {
		opacity: 0.6;
	}
</style>
