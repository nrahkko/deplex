<script lang="ts">
	// Deplex 0.3: Sonarr-, Radarr- tai Seerr-yhteys asennusvelhossa ja ylläpidossa (Asetukset → Liitännäiset).
	// 0.20.0: myös Immich (Kuvat): vain osoitteet; avaimen liittää jokainen tilin pääprofiili itse.
	// 0.3.1: myös RomM (pelirivit etusivulle); avaimen paikalla RomM:n API-tunnus vain lukuoikeuksin.
	// Avain lähetetään vain tallennettaessa; tallennettua avainta ei koskaan palauteta (kenttä jää tyhjäksi).
	import { untrack } from 'svelte';
	import { api, ApiError } from '$lib/api';
	import { ts } from '$lib/i18n/setup';

	export type Ryhma = 'sonarr' | 'radarr' | 'seerr' | 'romm' | 'immich';
	export type Tila = {
		locked?: boolean;
		active?: boolean;
		url?: string | null;
		publicUrl?: string;
		hasKey?: boolean;
		wishUser?: number | null;
		adminUser?: number | null;
	};

	let { ryhma, nimi, tila = {}, onsaved }: { ryhma: Ryhma; nimi: string; tila?: Tila; onsaved?: () => void } = $props();

	// Lomake alkaa tallennetuista arvoista; sen jälkeen käyttäjä muokkaa omaa kopiotaan.
	const t0 = untrack(() => tila);
	let url = $state(t0.url ?? '');
	let publicUrl = $state(t0.publicUrl ?? '');
	let key = $state('');
	let hasKey = $state(!!t0.hasKey);
	let active = $state(!!t0.active);
	let users = $state<{ id: number; name: string; admin: boolean }[]>([]);
	let wishUser = $state<number>(t0.wishUser ?? 0);
	let adminUser = $state<number>(t0.adminUser ?? 0);
	let viesti = $state<string | null>(null);
	let virhe = $state<string | null>(null);
	let busy = $state(false);

	const body = () => ({
		arvo: { url, publicUrl, ...(ryhma === 'seerr' ? { wishUser: wishUser || null, adminUser: adminUser || null } : {}) },
		salaisuudet: key.trim() ? { apiKey: key.trim() } : {}
	});

	function selitys(err: unknown): string {
		if (err instanceof ApiError) return (typeof err.data?.message === 'string' ? err.data.message : null) ?? err.code;
		return 'network';
	}

	async function hae() {
		busy = true;
		virhe = viesti = null;
		try {
			const r = await api<{ version?: string; users?: { id: number; name: string; admin: boolean }[] }>(
				'POST',
				`/api/admin/jarjestelma/${ryhma}/testaa`,
				body()
			);
			users = r.users ?? [];
			if (!wishUser) wishUser = users.find((u) => !u.admin)?.id ?? 0;
			viesti = `✓ ${r.version ?? ''}`;
		} catch (err) {
			virhe = selitys(err);
		} finally {
			busy = false;
		}
	}

	async function tallenna() {
		busy = true;
		virhe = viesti = null;
		try {
			const r = await api<{ test?: { version?: string; games?: number } }>('PUT', `/api/admin/jarjestelma/${ryhma}`, body());
			viesti = typeof r.test?.games === 'number' ? ts.ob.svcGames(r.test.games) : ts.ob.svcSaved(r.test?.version ?? '');
			hasKey = hasKey || !!key.trim();
			key = '';
			active = true;
			onsaved?.();
		} catch (err) {
			virhe = selitys(err);
		} finally {
			busy = false;
		}
	}

	async function poista() {
		busy = true;
		virhe = viesti = null;
		try {
			await api('DELETE', `/api/admin/jarjestelma/${ryhma}`);
			url = publicUrl = key = '';
			hasKey = active = false;
			users = [];
			onsaved?.();
		} catch (err) {
			virhe = selitys(err);
		} finally {
			busy = false;
		}
	}

	const valittuAdmin = $derived(users.find((u) => u.id === wishUser)?.admin ?? false);
	const romm = $derived(ryhma === 'romm');
	const immich = $derived(ryhma === 'immich');
	const paikka: Record<Ryhma, string> = {
		seerr: 'http://jellyseerr:5055',
		sonarr: 'http://sonarr:8989',
		radarr: 'http://radarr:7878',
		romm: 'http://romm:8080',
		immich: 'http://immich-server:2283'
	};
	// 0.21.1: aloitusohje uudelle käyttäjälle (Immichille sen kotisivu). Palvelun omat, viralliset sivut.
	const ohje: Record<Ryhma, { url: string; nimi: string } | null> = {
		sonarr: { url: 'https://wiki.servarr.com/sonarr/quick-start-guide', nimi: 'Sonarr' },
		radarr: { url: 'https://wiki.servarr.com/radarr/quick-start-guide', nimi: 'Radarr' },
		seerr: { url: 'https://docs.seerr.dev/getting-started/', nimi: 'Seerr' },
		romm: null,
		immich: { url: 'https://immich.app', nimi: 'Immich' }
	};
</script>

<form class="yhteys" data-yhteys={ryhma} onsubmit={(e) => { e.preventDefault(); tallenna(); }}>
	<h3>{nimi}{#if active}<span class="ok" aria-label="ok"> ●</span>{/if}</h3>
	{#if ohje[ryhma]}
		<p class="hint"><a href={ohje[ryhma]?.url} target="_blank" rel="noopener noreferrer" data-ohjelinkki>{immich ? ts.ob.svcHome(ohje[ryhma]?.nimi ?? '') : ts.ob.svcGuide(ohje[ryhma]?.nimi ?? '')}</a></p>
	{/if}
	{#if tila.locked}
		<p class="hint">{ts.ob.svcLocked}</p>
	{:else}
		<label class="f"><span>{ts.ob.svcUrl}</span>
			<input class="input big" type="url" required placeholder={paikka[ryhma]} bind:value={url} />
		</label>
		<p class="hint">{romm ? ts.ob.svcRommUrlHint : immich ? ts.ob.svcImmichUrlHint : ts.ob.svcUrlHint(paikka[ryhma])}</p>
		<label class="f"><span>{romm ? ts.ob.svcRommPublic : immich ? ts.ob.svcImmichPublic : ts.ob.svcPublic}</span><input class="input big" type="url" placeholder="https://…" bind:value={publicUrl} data-julkinen /></label>
		{#if romm}<p class="hint">{ts.ob.svcRommPublicHint}</p>{/if}
		{#if immich}
			<p class="hint" data-immich-ohje>{ts.ob.svcImmichHint}</p>
		{:else}
		<label class="f"><span>{romm ? ts.ob.svcRommKey : ts.ob.svcKey}</span>
			<input class="input big" type="password" autocomplete="off" required={!hasKey} bind:value={key} data-avain />
		</label>
		<p class="hint">{hasKey ? (romm ? ts.ob.svcRommKeySaved : ts.ob.svcKeySaved) : romm ? ts.ob.svcRommKeyHint : ts.ob.svcKeyHint}</p>
		{/if}
		{#if ryhma === 'seerr'}
			{#if users.length}
				<label class="f"><span>{ts.ob.svcWishUser}</span>
					<select class="big" bind:value={wishUser} data-toivekayttaja>
						<option value={0}>{ts.ob.svcNone}</option>
						{#each users as u (u.id)}<option value={u.id}>{u.name}{u.admin ? ' (admin)' : ''}</option>{/each}
					</select>
				</label>
				<p class="hint">{valittuAdmin ? ts.ob.svcAdminWarn : ts.ob.svcWishHint}</p>
				<label class="f"><span>{ts.ob.svcAdminUser}</span>
					<select class="big" bind:value={adminUser}>
						<option value={0}>{ts.ob.svcNone}</option>
						{#each users as u (u.id)}<option value={u.id}>{u.name}{u.admin ? ' (admin)' : ''}</option>{/each}
					</select>
				</label>
			{/if}
			<div class="napit">
				<button class="btn" type="button" disabled={busy || !url} onclick={hae} data-hae>{ts.ob.svcTest}</button>
				<button class="btn primary" type="submit" disabled={busy || !wishUser}>{ts.ob.svcSave}</button>
				{#if active}<button class="link" type="button" disabled={busy} onclick={poista}>{ts.ob.svcRemove}</button>{/if}
			</div>
		{:else}
			<div class="napit">
				<button class="btn primary" type="submit" disabled={busy || !url}>{ts.ob.svcSave}</button>
				{#if active}<button class="link" type="button" disabled={busy} onclick={poista}>{ts.ob.svcRemove}</button>{/if}
			</div>
		{/if}
	{/if}
	{#if viesti}<p class="hint good" role="status">{viesti}</p>{/if}
	{#if virhe}<p class="err" role="alert">{virhe}</p>{/if}
</form>

<style>
	.yhteys {
		display: grid;
		gap: 0.5rem;
		padding: 1rem;
		border: 1px solid var(--v-line, var(--line, rgb(127 127 127 / 0.3)));
		border-radius: 14px;
	}
	h3 {
		margin: 0;
		font-size: 1.05rem;
	}
	.ok {
		color: #2e9d5b;
	}
	.f {
		display: grid;
		gap: 0.25rem;
	}
	.f span {
		font-size: 0.85rem;
		opacity: 0.8;
	}
	.napit {
		display: flex;
		flex-wrap: wrap;
		gap: 0.6rem;
		align-items: center;
	}
	.hint {
		margin: 0;
		font-size: 0.85rem;
		opacity: 0.75;
	}
	.good {
		color: #2e9d5b;
		opacity: 1;
	}
	.err {
		margin: 0;
		color: #c0392b;
	}
</style>
