<script lang="ts">
	import '@fontsource-variable/schibsted-grotesk';
	import '@fontsource-variable/newsreader/opsz.css';
	import '$lib/styles/app.css';
	import '$lib/styles/ulkoasut.css';

	import type { Snippet } from 'svelte';
	import { onMount, untrack } from 'svelte';
	import { goto, afterNavigate } from '$app/navigation';
	import { page } from '$app/state';
	import { cast } from '$lib/cast.svelte';
	import { bugReport } from '$lib/bugreport.svelte';
	import { installDiagnostics } from '$lib/diagnostics';
	import { catalog } from '$lib/catalog.svelte';
	import { t } from '$lib/i18n';
	import { livetv } from '$lib/livetv.svelte';
	import { music } from '$lib/music.svelte';
	import { session } from '$lib/session.svelte';
	import { matka } from '$lib/matka.svelte';
	import { seuraaTallenteita } from '$lib/tyopoytailmoitukset';
	import LatausLista from '$lib/components/LatausLista.svelte';
	import PaivitysIlmoitus from '$lib/components/PaivitysIlmoitus.svelte';
	import { soitin } from '$lib/soitin.svelte';
	import { installSpatialNav } from '$lib/spatial';
	import { merkitseSisainen, takaisin } from '$lib/nav';
	import BugReport from '$lib/components/BugReport.svelte';
	import TekstitysIkkuna from '$lib/components/TekstitysIkkuna.svelte';
	import { tekstitys } from '$lib/tekstitys.svelte';
	import CastBar from '$lib/components/CastBar.svelte';
	import Header from '$lib/components/Header.svelte';
	import Login from '$lib/components/Login.svelte';
	import MiniPlayer from '$lib/components/MiniPlayer.svelte';
	import RadioBar from '$lib/components/RadioBar.svelte';
	import { radiopaja } from '$lib/radiopaja.svelte';
	import ProfilePicker from '$lib/components/ProfilePicker.svelte';
	import { android, androidille } from '$lib/android';
	import SetPin from '$lib/components/SetPin.svelte';

	let { children }: { children: Snippet } = $props();

	const me = $derived(session.me);
	const profile = $derived(me?.profile ?? null);
	// beta.33: soittimen profiiliasetukset (tekstityksen tausta ja väri, seuraava jakso).
	$effect(() => {
		soitin.load(profile?.id ?? null);
	});
	const pinReset = $derived(page.url.searchParams.get('pinreset') === '1' && !!me?.reauthFresh);
	// Pääprofiilin PIN asetetaan ennen kuin mitään muuta näytetään.
	const needOwnerPin = $derived(!!me && !me.ownerHasPin && profile?.kind === 'owner');
	// Soittimet (elokuva ja suora lähetys) täyttävät ruudun.
	const immersive = $derived((page.route.id?.startsWith('/katso') || page.route.id === '/tv/[id]') ?? false);
	const engineReady = $derived(me?.engine.ready ?? true);
	// Television liittäminen ei vaadi profiilia: sivu näytetään heti kirjautumisen jälkeen.
	const pairing = $derived(page.route.id === '/liita');
	// J3: asennusvelho ja kirjautumissivu näytetään istunnon tilasta riippumatta.
	const standalone = $derived(page.route.id === '/setup' || page.route.id === '/login' || page.route.id === '/kutsu/[token]' || page.route.id === '/palauta/[token]');
	$effect(() => {
		if (session.methods?.needsSetup && page.route.id !== '/setup') goto('/setup', { replaceState: true });
	});

	// Ensimmäinen sovelluksen sisäinen siirtymä (from ≠ null) sallii history.back():n.
	afterNavigate((nav) => {
		if (nav.from) merkitseSisainen();
	});

	onMount(() => {
		const offDiag = installDiagnostics();
		// 0.28.0: matkalataukset (tiedot laitteen muistista; toimii myös ilman verkkoa).
		matka.init();
		session.loadConfig();
		session.loadMethods();
		session.refresh();
		const offNav = installSpatialNav(() => takaisin('/'));
		// Palatessa välilehdelle tila tarkistetaan: pääprofiili on voinut lukittua.
		const onVisible = () => {
			if (document.visibilityState === 'visible' && session.status === 'ready') session.refresh();
		};
		document.addEventListener('visibilitychange', onVisible);
		window.addEventListener('keydown', onMediaKey);
		// 0.40.0: työpöytäsovelluksen ilmoitus valmistuneista tallenteista.
		const offTallenteet = seuraaTallenteita();
		return () => {
			offTallenteet();
			offDiag();
			offNav();
			document.removeEventListener('visibilitychange', onVisible);
			window.removeEventListener('keydown', onMediaKey);
		};
	});

	$effect(() => {
		if (profile && engineReady) {
			catalog.load(profile.id);
			livetv.load(profile.id);
		}
	});

	// 0.28.0: palvelimen asetus ja istunto selvillä → service worker (vain selain) ja keskeneräiset lataukset jatkuvat.
	// 0.34.3: asetus() lukee ja kirjoittaa latauslistan (työpöytäsovelluksessa joka kutsulla), joten sen sisäiset lukemiset
	// eivät saa olla tämän efektin riippuvuuksia: muuten efekti käynnisti itsensä heti uudelleen (tuhansia
	// sovelluskutsuja sekunnissa, jumiset valikot ja jatkuva suoritinkuorma).
	$effect(() => {
		const kaytossa = session.matka;
		if (kaytossa !== null && session.status === 'ready' && profile) untrack(() => matka.asetus(kaytossa));
	});

	// Televisio: tila haetaan, kun profiili on valittu (kaukosäädin näkyy kaikissa näkymissä).
	$effect(() => {
		if (profile) cast.start();
		else cast.stopPolling();
	});

	// Musiikki kuuluu profiilille: vaihto, lukitus tai uloskirjautuminen lopettaa toiston.
	let musicProfile: string | null = null;
	$effect(() => {
		const pid = profile?.id ?? null;
		if (musicProfile !== null && pid !== musicProfile) {
			music.stop();
			radiopaja.stop();
		}
		musicProfile = pid;
	});

	// Mediapainikkeet (kaukosäädin, näppäimistö) ohjaavat musiikkia, kun video ei ole auki.
	function onMediaKey(e: KeyboardEvent): void {
		if (immersive || !music.active || e.defaultPrevented) return;
		const actions: Record<string, () => void> = {
			MediaPlayPause: () => music.toggle(),
			MediaPlay: () => {
				if (!music.playing) music.toggle();
			},
			MediaPause: () => music.pause(),
			MediaTrackNext: () => music.next(),
			MediaTrackPrevious: () => music.previous(),
			MediaStop: () => music.stop()
		};
		const run = actions[e.key];
		if (run) {
			e.preventDefault();
			run();
		}
	}

	// Moottori käynnistyy: tila tarkistetaan kunnes se vastaa.
	$effect(() => {
		if (session.status !== 'ready' || engineReady) return;
		const timer = setInterval(() => session.refresh(), 10_000);
		return () => clearInterval(timer);
	});

	// 0.23.0: puhelinsovelluksessa kirjautuminen ja profiilin valinta tehdään sovelluksessa (sama istunto soittimelle).
	const sovelluksessa = android();
	const sovellusOdottaa = $derived(
		sovelluksessa && (session.status === 'anon' || (session.status !== 'loading' && session.status !== 'offline' && !!me && !profile && !pairing && !pinReset))
	);
	let sovellukselle = '';
	$effect(() => {
		const pyynto = !sovellusOdottaa ? '' : session.status === 'anon' || !me ? 'istunto' : 'profiilit';
		if (pyynto && pyynto !== sovellukselle) androidille({ t: pyynto as 'istunto' | 'profiilit' });
		sovellukselle = pyynto;
	});

	function pinDone() {
		if (page.url.searchParams.has('pinreset')) goto('/', { replaceState: true });
	}
</script>

{#if standalone}
	<main id="sisalto" tabindex="-1">{@render children()}</main>
{:else if session.status === 'loading'}
	<div class="splash" aria-busy="true" aria-label={t.app.loading}></div>
{:else if session.status === 'offline' && matka.lataukset.length > 0}
	<!-- 0.28.0: ilman verkkoa sovellus näyttää lataukset (matkalla). -->
	<main class="page offline-lataukset" id="sisalto" tabindex="-1" style="padding-top: max(2rem, env(safe-area-inset-top))"><LatausLista offline /></main>
{:else if session.status === 'offline'}
	<main id="sisalto" tabindex="-1"><Login offline /></main>
{:else if sovellusOdottaa}
	<div class="splash" aria-busy="true" aria-label={t.app.loading} data-android-odottaa></div>
{:else if session.status === 'anon' || !me}
	<main id="sisalto" tabindex="-1"><Login /></main>
{:else if pairing}
	<main id="sisalto" tabindex="-1">{@render children()}</main>
{:else if pinReset && !profile}
	<SetPin reset ondone={pinDone} />
{:else if !profile}
	<ProfilePicker />
{:else if needOwnerPin}
	<SetPin ondone={pinDone} />
{:else}
	<div class={`shell subs-${profile.subtitleSize} subs-bg-${soitin.prefs?.subtitleBackground ?? 'box'} subs-c-${soitin.prefs?.subtitleColor ?? 'white'}`} class:immersive class:with-player={(music.active || radiopaja.active || !!cast.active) && !immersive} class:with-two={(music.active || radiopaja.active) && !!cast.active && !immersive}>
		{#if !immersive}<Header />{/if}
		<main id="sisalto" tabindex="-1">
			{#if !engineReady}
				<p class="engine notice" role="status">{me.engine.error ? t.app.engineDown : t.app.engineStarting}</p>
			{/if}
			{@render children()}
		</main>
		{#if !immersive}<MiniPlayer /><RadioBar /><CastBar />{/if}
		{#if bugReport.isOpen}<BugReport />{/if}
		<PaivitysIlmoitus />
		{#if tekstitys.isOpen}<TekstitysIkkuna />{/if}
	</div>
{/if}

<style>
	.splash {
		min-height: 100vh;
		min-height: 100dvh;
	}

	.shell {
		min-height: 100vh;
		min-height: 100dvh;
	}

	/* Pienoissoitin ei peitä sivun viimeistä riviä. */
	.shell.with-player main {
		padding-bottom: calc(var(--player-h) + 1.2rem + env(safe-area-inset-bottom));
	}

	.shell.with-two main {
		padding-bottom: calc(2 * var(--player-h) + 2.4rem + env(safe-area-inset-bottom));
	}

	main:focus {
		outline: none;
	}

	.engine {
		position: relative;
		z-index: 5;
		margin: 5.2rem var(--gutter) -3.6rem;
		max-width: 46rem;
	}
</style>
