<script lang="ts">
	import { t } from '$lib/i18n';
	import type { RadioSourceRow } from '$lib/types';

	let { rows, kind }: { rows: RadioSourceRow[]; kind: 'kanava' | 'podcast' } = $props();
	const mine = $derived(rows.filter((r) => r.kind === kind));
</script>

{#if mine.length}
	<section class="requests" data-radio-requests={kind}>
		<h3>{t.radiopaja.requestsTitle}</h3>
		<ul>
			{#each mine as r (r.id)}
				<li class={`st-${r.status}`} data-radio-request={r.status}>
					<span class="name">{r.name || r.url}</span>
					<span class="host">{r.host}</span>
					<span class="status">{t.radiopaja.statuses[r.status] ?? r.status}</span>
					{#if r.reason && (r.status === 'hylatty' || r.status === 'virhe')}<span class="reason">{t.wishes.reasonLabel(r.reason)}</span>{/if}
				</li>
			{/each}
		</ul>
	</section>
{/if}

<style>
	.requests {
		display: grid;
		gap: 0.5rem;
		margin-top: 1.4rem;
		max-width: 52rem;
	}

	h3 {
		font-size: var(--fs-m);
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 0.4rem;
	}

	li {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 0.3rem 0.8rem;
		padding: 0.45rem 0.7rem;
		border-radius: 10px;
		border: 1px solid var(--line);
		border-left: 3px solid var(--sun);
	}

	li.st-lisatty {
		border-left-color: var(--lichen);
	}

	li.st-hylatty,
	li.st-virhe {
		border-left-color: var(--lingon);
	}

	.name {
		font-weight: 600;
		overflow-wrap: anywhere;
	}

	.host,
	.status,
	.reason {
		font-size: var(--fs-s);
		color: var(--frost);
	}

	.status {
		margin-left: auto;
	}

	.reason {
		flex-basis: 100%;
	}
</style>
