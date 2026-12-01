<script lang="ts">
	// J3: paikallinen kirjautuminen (ydin ohjaa tänne /auth/login-polulta, kun OIDC:tä ei käytetä
	// tai paikallisia tilejä on). ?reauth=1 = tuore tunnistus nykyiselle istunnolle.
	import { page } from '$app/state';
	import { goto } from '$app/navigation';
	import Login from '$lib/components/Login.svelte';
	import { session } from '$lib/session.svelte';

	const next = $derived(page.url.searchParams.get('next') || '/');
	const reauth = $derived(page.url.searchParams.get('reauth') === '1');

	// Jo kirjautunut ilman reauth-pyyntöä: suoraan perille.
	$effect(() => {
		if (!reauth && session.status === 'ready') goto(next, { replaceState: true });
	});
</script>

<Login {next} {reauth} ondone={() => goto(next, { replaceState: true })} />
