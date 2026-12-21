<script lang="ts">
	import { open, save } from '@tauri-apps/plugin-dialog';
	import { commands, type DatabaseInfo } from './bindings.ts';
	import { reloadApp, screenError } from './api.ts';

	// Spec 021: choose which database file NeWT uses. The dialogs only pick a
	// path; every check is in the core. The last file is remembered.
	let { info, onSwitched = reloadApp }: { info: DatabaseInfo; onSwitched?: () => void } = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);

	/** Runs one switch; on success the app starts over on the new file. */
	async function run(action: () => Promise<boolean>) {
		busy = true;
		error = null;
		try {
			if (await action()) onSwitched();
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy = false;
		}
	}

	const openFile = () =>
		run(async () => {
			const path = await open({
				multiple: false,
				filters: [
					{ name: 'NeWT database', extensions: ['db', 'sqlite'] },
					{ name: 'All files', extensions: ['*'] }
				]
			});
			if (typeof path !== 'string') return false;
			await commands.openDatabaseFile(path);
			return true;
		});

	const newFile = () =>
		run(async () => {
			const path = await save({
				defaultPath: 'NeWT data.db',
				filters: [{ name: 'NeWT database', extensions: ['db'] }]
			});
			if (typeof path !== 'string') return false;
			await commands.newDatabaseFile(path);
			return true;
		});

	const openSample = () =>
		run(async () => {
			await commands.openSampleDatabase();
			return true;
		});

	const resetSample = () =>
		run(async () => {
			await commands.resetSampleDatabase();
			return true;
		});

	const backToOwn = () =>
		run(async () => {
			await commands.useOwnDatabase();
			return true;
		});
</script>

<div class="card">
	<h2>Database</h2>
	<p>
		<b>Open now:</b>
		{#if info.kind === 'own'}Your own data{:else if info.kind === 'sample'}The sample data (made-up
			numbers){:else}Another database{/if}
		<br /><code>{info.path}</code>
	</p>
	{#if info.notice}<p class="err" role="alert">{info.notice}</p>{/if}
	<p>
		NeWT shows one database at a time and opens the last one again next time. Your own data is
		never changed while another file is open.
	</p>
	<div class="actions">
		<button class="btn" type="button" disabled={busy} onclick={openFile}>Open database…</button>
		<button class="btn" type="button" disabled={busy} onclick={newFile}>New database…</button>
		{#if info.kind !== 'sample'}
			<button class="btn" type="button" disabled={busy} onclick={openSample}
				>Open the sample data</button
			>
		{:else}
			<button class="btn" type="button" disabled={busy} onclick={resetSample}
				>Reset the sample data</button
			>
		{/if}
		{#if info.kind !== 'own'}
			<button class="btn pri" type="button" disabled={busy} onclick={backToOwn}
				>Back to my data</button
			>
		{/if}
	</div>
	{#if info.kind === 'sample'}
		<p class="muted">Resetting throws away everything you changed in the sample.</p>
	{/if}
	{#if error}<p class="err" role="alert">{error}</p>{/if}
</div>

<style>
	code {
		word-break: break-all;
	}
</style>
