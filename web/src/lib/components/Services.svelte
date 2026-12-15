<script lang="ts">
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import Icon from './Icon.svelte';

	// Palvelut toimivat omissa osoitteissaan ja kirjaavat sisään omalla tavallaan (usein sama OIDC-tunnus).
	// Ydin päättää, mitkä niistä näkyvät aktiiviselle profiilille.
	const ICONS: Record<string, string> = {
		kuvat: 'kuvat',
		pilvi: 'pilvi',
		tekoaly: 'tekoaly',
		pelit: 'pelit',
		musiikki: 'musiikki',
		livetv: 'tv'
	};
	// Liitännäisen tyypin (`tyyppi=`) kuvake, kun tunnisteelle ei ole omaa.
	const KIND_ICONS: Record<string, string> = {
		kuvat: 'kuvat',
		immich: 'kuvat',
		pilvi: 'pilvi',
		nextcloud: 'pilvi',
		tekoaly: 'tekoaly',
		ai: 'tekoaly',
		pelit: 'pelit',
		romm: 'pelit',
		sonarr: 'series',
		radarr: 'film'
	};
	const icon = (m: { id: string; kind?: string; icon?: string | null }) => m.icon ?? ICONS[m.id] ?? KIND_ICONS[m.kind ?? ''] ?? 'grid';
	// 0.36.0: kortin oma korostusväri (ylläpidon linkkikortit).
	const vari = (m: { color?: string | null }) => (m.color ? `--kortti-vari: ${m.color}` : undefined);

	// Kodin ulkopuolella kotiverkon palvelu näytetään korttina ilman linkkiä (26.10.2026):
	// linkki veisi varmennevirheeseen, koska nimeä ei julkaista internetiin.
	const away = (m: { reachable?: boolean }) => m.reachable === false;

	function host(url: string): string {
		try {
			return new URL(url).host;
		} catch {
			return '';
		}
	}
</script>

{#if catalog.modules.length}
	<section class="services" aria-labelledby="palvelut" data-osa="palvelut">
		<h2 id="palvelut">{t.services.title}</h2>
		<ul>
			{#each catalog.modules as m (m.id)}
				<li>
					{#if away(m)}
						<div class="card away" aria-disabled="true" style={vari(m)}>
							<span class="icon"><Icon name={icon(m)} size="1.45em" /></span>
							<span class="text">
								<span class="label">{m.label}</span>
								<span class="desc note">{m.awayMessage || t.services.homeOnly}</span>
							</span>
						</div>
					{:else}
						<a class="card" href={m.url} rel="noopener" aria-label={`${m.label}, ${t.services.leaves}`} style={vari(m)}>
							<span class="icon"><Icon name={icon(m)} size="1.45em" /></span>
							<span class="text">
								<span class="label">{m.label}</span>
								<span class="desc">{m.description || t.services.descriptions[m.id] || host(m.url)}</span>
							</span>
							<span class="out"><Icon name="ulos" size="1em" /></span>
						</a>
					{/if}
				</li>
			{/each}
		</ul>
	</section>
{/if}

<style>
	.services {
		margin-top: 2.2rem;
		padding: 0 var(--gutter);
	}

	h2 {
		font-size: var(--fs-l);
		font-weight: 650;
		margin-bottom: 0.7rem;
	}

	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 15.5rem), 1fr));
		gap: 0.8rem;
		max-width: 72rem;
	}

	.card {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: 0.9rem;
		padding: 0.85rem 1rem;
		border-radius: 12px;
		border: 1px solid var(--line);
		background: color-mix(in oklab, var(--night-1) 88%, transparent);
		transition:
			border-color 0.15s var(--ease),
			background 0.15s var(--ease);
	}

	a.card:hover {
		border-color: var(--frost);
		background: var(--night-2);
	}

	a.card:focus-visible {
		border-radius: 12px;
		border-color: var(--sun);
	}

	.icon {
		display: grid;
		place-items: center;
		width: 2.7rem;
		height: 2.7rem;
		border-radius: 50%;
		color: var(--kortti-vari, var(--sun));
		background: color-mix(in oklab, var(--kortti-vari, var(--sun)) 16%, transparent);
	}

	.text {
		display: grid;
		min-width: 0;
	}

	.label {
		font-weight: 650;
	}

	.desc {
		color: var(--frost);
		font-size: var(--fs-s);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.out {
		color: var(--mist);
	}

	.away {
		grid-template-columns: auto 1fr;
		border-style: dashed;
		cursor: default;
	}

	.away .icon {
		color: var(--frost);
		background: color-mix(in oklab, var(--frost) 14%, transparent);
	}

	/* Viesti saa rivittyä: se on koko kortin sisältö kodin ulkopuolella. */
	.desc.note {
		white-space: normal;
		overflow: visible;
		line-height: 1.35;
	}
</style>
