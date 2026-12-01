<script lang="ts">
	import { AvatarError, squareJpeg } from '$lib/avatar';
	import { t } from '$lib/i18n';

	// Profiilikuvan lisäys, vaihto ja poisto (kuvan näyttää kutsuja). Lähetys ja oikeudet
	// ovat kutsujan: `upload` saa kuvan tai null = poisto ja palauttaa virheilmoituksen tai null.
	let {
		image,
		upload
	}: {
		image: string | null | undefined;
		upload: (blob: Blob | null) => Promise<string | null>;
	} = $props();

	let input = $state<HTMLInputElement>();
	let busy = $state(false);
	let error = $state('');

	async function pick(e: Event & { currentTarget: HTMLInputElement }): Promise<void> {
		const file = e.currentTarget.files?.[0];
		e.currentTarget.value = '';
		if (!file) return;
		busy = true;
		error = '';
		try {
			const problem = await upload(await squareJpeg(file));
			if (problem) error = problem;
		} catch (err) {
			error = err instanceof AvatarError && err.reason === 'small' ? t.settings.avatarTooSmall : t.settings.avatarUnreadable;
		} finally {
			busy = false;
		}
	}

	async function remove(): Promise<void> {
		busy = true;
		error = '';
		const problem = await upload(null);
		if (problem) error = problem;
		busy = false;
	}
</script>

<div class="avatar-edit">
	<div class="col">
		<div class="row">
			<button class="btn" type="button" disabled={busy} onclick={() => input?.click()}>
				{image ? t.settings.avatarChange : t.settings.avatarAdd}
			</button>
			{#if image}
				<button class="btn quiet" type="button" disabled={busy} onclick={remove}>{t.settings.avatarRemove}</button>
			{/if}
		</div>
		<p class="hint">{t.settings.avatarHint}</p>
		{#if error}<p class="notice error" role="alert">{error}</p>{/if}
	</div>
	<input bind:this={input} class="file" type="file" accept="image/jpeg,image/png,image/webp" tabindex="-1" onchange={pick} />
</div>

<style>
	.avatar-edit {
		display: flex;
		align-items: center;
	}

	.col {
		display: grid;
		gap: 0.35rem;
		min-width: 0;
	}

	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 0.5rem;
	}

	.hint {
		margin: 0;
		color: var(--frost);
		font-size: var(--fs-s);
	}

	.file {
		display: none;
	}
</style>
