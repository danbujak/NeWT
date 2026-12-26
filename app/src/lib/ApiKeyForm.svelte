<script lang="ts">
	import Details from './Details.svelte';
	import { saveKey } from './assistant.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';

	// The box for an API key (spec 039). The core checks the key and keeps it;
	// the page holds it only until then.
	let { onsaved }: { onsaved?: () => void } = $props();

	let key = $state('');
	let saving = $state(false);
	let error = $state<string | null>(null);
	holdUnsaved(() => key.trim() !== '');

	async function save() {
		if (!key.trim() || saving) return;
		saving = true;
		error = await saveKey(key);
		saving = false;
		if (error === null) {
			key = '';
			onsaved?.();
		}
	}
</script>

<form
	onsubmit={(e) => {
		e.preventDefault();
		void save();
	}}
>
	<label class="f">
		API key
		<input type="password" autocomplete="off" spellcheck="false" bind:value={key} />
	</label>
	<button class="btn" type="submit" disabled={saving || !key.trim()}
		>{saving ? 'Checking…' : 'Save'}</button
	>
	{#if error}<p class="err" role="alert">{error}</p>{/if}
	<Details>
		<p>Make a key and add credit at <code>platform.claude.com</code>.</p>
		<p>
			Sent: your messages, the figures a question needs, today's date and your display currency. No
			account numbers or notes. Anthropic keeps API requests for a limited time under its policy.
		</p>
		<p>
			The key is kept in this computer's keychain, never in your database, a backup or an export.
			Saving sends one request with no data of yours, to check it.
		</p>
	</Details>
</form>

<style>
	form {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 8px;
		overflow-wrap: anywhere;
	}
	label {
		width: 100%;
	}
</style>
