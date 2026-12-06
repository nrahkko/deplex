<script lang="ts">
	import { get, post } from '$lib/api';
	import { t } from '$lib/i18n';
	import { session } from '$lib/session.svelte';
	import type { WishRow } from '$lib/types';
	import Icon from './Icon.svelte';

	// beta.19: toivojan ilmoitukset etusivulla – hylkäys syineen ja kirjastoon tulo. Ilmoitus
	// häviää, kun sen kuittaa (Selvä) tai avaa (Katso).

	let notices = $state<WishRow[]>([]);
	let loadedFor = '';

	// Asetukset (session.wishes) latautuvat sivun rinnalla, ja profiilin vaihto tuo omat ilmoitukset.
	$effect(() => {
		const pid = session.me?.profile?.id ?? '';
		if (!(session.wishes || session.songWishes) || !pid || loadedFor === pid) return;
		loadedFor = pid;
		get<{ notices: WishRow[] }>('/api/toiveet/ilmoitukset')
			.then((r) => {
				if (loadedFor === pid) notices = r.notices;
			})
			.catch(() => {
				/* ilmoitukset ovat lisä: virhe ei näy */
			});
	});

	async function ack(n: WishRow): Promise<void> {
		notices = notices.filter((x) => x.id !== n.id);
		try {
			await post('/api/toiveet/ilmoitukset/kuittaa', { ids: [n.id] });
		} catch {
			/* näkyy uudelleen seuraavalla kerralla */
		}
	}
</script>

{#if notices.length}
	<section class="page notices" aria-label={t.wishes.noticesLabel} data-wish-notices>
		{#each notices as n (n.id)}
			<div class={`notice-card st-${n.status}`} role="status" data-wish-notice={n.status}>
				<span class="icon" aria-hidden="true"><Icon name={n.status === 'kirjastossa' ? 'check' : 'wish'} /></span>
				<div class="text">
					<p class="title">
						{n.status === 'kirjastossa'
							? t.wishes.noticeArrived(n.title)
							: n.status === 'ei_loytynyt'
								? t.songs.noticeNotFound(n.title)
								: t.wishes.noticeDeclined(n.title)}
					</p>
					{#if (n.status === 'hylatty' || n.status === 'ei_loytynyt') && n.reason}<p class="reason">{t.wishes.reasonLabel(n.reason)}</p>{/if}
				</div>
				<div class="actions">
					{#if n.status === 'kirjastossa'}
						{#if n.itemId && n.type === 'music'}
							<a class="btn primary" href={`/albumi/${n.itemId}`} onclick={() => ack(n)}><Icon name="play" />{t.songs.listen}</a>
						{:else if n.itemId}
							<a class="btn primary" href={`/kohde/${n.itemId}`} onclick={() => ack(n)}><Icon name="play" />{t.wishes.watch}</a>
						{:else}
							<a class="btn" href={`/haku?q=${encodeURIComponent(n.title)}`} onclick={() => ack(n)}><Icon name="search" />{t.wishes.find}</a>
						{/if}
					{/if}
					<button type="button" class="btn quiet" onclick={() => ack(n)} data-wish-notice-ok>{t.wishes.ok}</button>
				</div>
			</div>
		{/each}
	</section>
{/if}

<style>
	.notices {
		display: grid;
		gap: 0.7rem;
		margin-top: 1.4rem;
	}

	.notice-card {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 0.8rem 1rem;
		max-width: 60rem;
		padding: 0.8rem 1rem;
		border-radius: 12px;
		border: 1px solid var(--line);
		background: var(--night-1);
		border-left: 3px solid var(--sun);
	}

	.notice-card.st-hylatty {
		border-left-color: var(--lingon);
	}

	.notice-card.st-kirjastossa {
		border-left-color: var(--lichen);
	}

	.icon {
		display: grid;
		place-items: center;
		width: 2.4rem;
		height: 2.4rem;
		border-radius: 50%;
		background: var(--night-2);
		color: var(--sun);
		flex: none;
	}

	.text {
		flex: 1;
		min-width: 12rem;
		display: grid;
		gap: 0.15rem;
	}

	.title {
		font-weight: 600;
	}

	.reason {
		color: var(--frost);
		font-size: var(--fs-s);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}

	.actions {
		display: flex;
		gap: 0.5rem;
	}

	.actions .btn {
		min-height: 2.4rem;
		padding: 0.35rem 0.9rem;
		font-size: var(--fs-s);
	}
</style>
