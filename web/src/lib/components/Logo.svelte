<script lang="ts">
	// 0.20.0 (palaute 7.12.2026): oma merkki Plexin nuolen sijaan. Keskiyön aurinko horisontin yllä ja sen
	// heijastus vedessä: rauhallinen, pohjoinen ja tunnistettava pienenäkin. Nimi tulee asetuksista (appName),
	// joten merkki toimii myös, jos ylläpitäjä on nimennyt palvelun uudelleen.
	let { nimi = 'Deplex', koko = '1.9rem' }: { nimi?: string; koko?: string } = $props();
</script>

<span class="logo" data-logo>
	<svg class="merkki" viewBox="0 0 32 32" width={koko} height={koko} aria-hidden="true" focusable="false">
		<defs>
			<clipPath id="logo-taivas"><rect x="0" y="0" width="32" height="19" /></clipPath>
		</defs>
		<rect x="1" y="1" width="30" height="30" rx="9" class="laatta" />
		<circle cx="16" cy="17" r="7.2" class="aurinko" clip-path="url(#logo-taivas)" />
		<path d="M6 20.5h20" class="horisontti" />
		<path d="M10 24h12M13.5 27h5" class="heijastus" />
	</svg>
	<span class="sana title-font">{nimi}</span>
</span>

<style>
	.logo {
		display: inline-flex;
		align-items: center;
		gap: 0.55rem;
		line-height: 1;
	}

	.merkki {
		flex: none;
		display: block;
	}

	.laatta {
		fill: color-mix(in oklab, var(--night-2, #1b2230) 88%, var(--sun, #d9a441));
		stroke: color-mix(in oklab, var(--sun, #d9a441) 45%, transparent);
		stroke-width: 1;
	}

	.aurinko {
		fill: var(--sun, #d9a441);
	}

	.horisontti,
	.heijastus {
		fill: none;
		stroke-linecap: round;
	}

	.horisontti {
		stroke: var(--snow, #f3f5f8);
		stroke-width: 1.8;
	}

	.heijastus {
		stroke: var(--sun, #d9a441);
		stroke-width: 1.6;
		opacity: 0.7;
	}

	.sana {
		font-size: var(--fs-xl, 1.6rem);
		font-weight: 600;
		letter-spacing: -0.02em;
		color: var(--snow, #f3f5f8);
	}
</style>
