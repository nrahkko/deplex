<script lang="ts">
	import { t } from '$lib/i18n';
	import KieliValinta from './KieliValinta.svelte';
	import { login, session } from '$lib/session.svelte';

	let { offline = false }: { offline?: boolean } = $props();
</script>

<main class="gate">
	<div class="sky" aria-hidden="true"></div>
	<!-- beta.29: kieli jo ennen kirjautumista. -->
	<div class="kieli"><KieliValinta compact /></div>
	<div class="card">
		<h1 class="title-font">{session.appName}</h1>
		{#if offline}
			<p class="muted">{t.app.offline}</p>
			<button class="btn primary" type="button" onclick={() => location.reload()}>{t.app.retry}</button>
		{:else}
			<p class="muted">{t.app.tagline}</p>
			<button class="btn primary" type="button" onclick={() => login()}>{t.app.login}</button>
			<p class="note">{t.app.loginNote}</p>
		{/if}
	</div>
</main>

<style>
	.gate {
		position: relative;
		min-height: 100vh;
		min-height: 100dvh;
		display: grid;
		place-items: center;
		padding: 2rem var(--gutter);
		overflow: hidden;
	}

	.kieli {
		position: absolute;
		top: 1rem;
		right: var(--gutter);
		z-index: 1;
	}

	/* Sininen hetki: taivas tummuu ylöspäin, horisontin alla hehkuu aurinko. */
	.sky {
		position: absolute;
		inset: 0;
		background:
			radial-gradient(70% 38% at 50% 62%, var(--sun-soft), transparent 70%),
			linear-gradient(180deg, var(--night-0) 0%, var(--night-1) 48%, color-mix(in oklab, var(--night-2) 80%, var(--sun) 6%) 61.5%, var(--night-0) 62%, var(--night-0) 100%);
	}

	.sky::after {
		content: '';
		position: absolute;
		left: 8%;
		right: 8%;
		top: 62%;
		height: 1px;
		background: linear-gradient(90deg, transparent, var(--sun), transparent);
		box-shadow: 0 0 24px 3px var(--sun-soft);
	}

	.card {
		position: relative;
		display: grid;
		justify-items: center;
		gap: 1.1rem;
		text-align: center;
		max-width: 26rem;
		transform: translateY(-9vh);
	}

	h1 {
		font-size: clamp(3rem, 2rem + 5vw, 5.6rem);
		line-height: 1;
		letter-spacing: -0.02em;
	}

	.note {
		font-size: var(--fs-s);
		color: var(--mist);
		max-width: 20rem;
	}
</style>
