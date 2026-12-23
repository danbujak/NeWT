<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { commands, type DatabaseInfo, type RecentEntry } from './bindings.ts';
	import { reloadApp, screenError } from './api.ts';
	import { database, refreshDatabase } from './databaseInfo.svelte.ts';
	import { withBusy } from './busy.svelte.ts';
	import {
		createDatabase,
		loadSampleDatabase,
		openDatabase,
		pickDatabaseToCreate,
		pickDatabaseToOpen
	} from './databaseFiles.ts';
	import RecentList from './RecentList.svelte';

	// Spec 025: the open database is an ordinary document. Rename it, save it
	// under a new name, open another, make a new one or load the sample, and
	// pick from the recent list. The dialogs only pick a path; every check is
	// in the core.
	let { info, onSwitched = reloadApp }: { info: DatabaseInfo; onSwitched?: () => void } = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);
	let renamed = $state(false);
	// The field starts with the name now shown; renaming refreshes `info`.
	// svelte-ignore state_referenced_locally
	let name = $state(info.name);
	let recent = $state<RecentEntry[]>([]);
	holdUnsaved(() => name.trim() !== info.name && !renamed);
	// Follows the shared name, so a restore that brings back another name shows.
	$effect(() => {
		if (database.info) name = database.info.name;
	});

	async function loadRecent() {
		try {
			recent = await commands.recentDatabases();
		} catch (e) {
			error = screenError(e).message;
		}
	}
	loadRecent();

	/** Runs one action; on success the app starts over on the new file. */
	async function run(action: () => Promise<boolean>) {
		busy = true;
		error = null;
		renamed = false;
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
			const path = await pickDatabaseToOpen();
			if (path === null) return false;
			await openDatabase(path);
			return true;
		});

	const newFile = () =>
		run(async () => {
			const path = await pickDatabaseToCreate('Untitled.db');
			if (path === null) return false;
			await createDatabase(path);
			return true;
		});

	const loadSample = () =>
		run(async () => {
			const path = await pickDatabaseToCreate('Sample.db');
			if (path === null) return false;
			await loadSampleDatabase(path);
			return true;
		});

	const saveAs = () =>
		run(async () => {
			const path = await pickDatabaseToCreate(`${info.name} copy.db`);
			if (path === null) return false;
			await withBusy('Saving a copy…', () => commands.saveDatabaseAs(path));
			return true;
		});

	/** Closes the database; the start screen shows. */
	async function close() {
		busy = true;
		error = null;
		try {
			await commands.closeDatabase();
			window.location.assign('/');
		} catch (e) {
			error = screenError(e).message;
			busy = false;
		}
	}

	const openRecent = (path: string) =>
		run(async () => {
			await openDatabase(path);
			return true;
		});

	async function removeRecent(path: string) {
		error = null;
		try {
			await commands.removeRecentDatabase(path);
			await loadRecent();
		} catch (e) {
			error = screenError(e).message;
		}
	}

	async function rename(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		error = null;
		renamed = false;
		try {
			name = await commands.renameDatabase(name);
			info = await refreshDatabase();
			renamed = true;
			await loadRecent();
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy = false;
		}
	}
</script>

<div class="card">
	<h2>Database</h2>
	<form class="rename" onsubmit={rename}>
		<label for="db-name">Name</label>
		<input id="db-name" type="text" maxlength="80" bind:value={name} disabled={busy} />
		<button class="btn" type="submit" disabled={busy}>Rename</button>
		{#if renamed}<span class="muted" role="status">Renamed.</span>{/if}
	</form>
	<p class="muted">
		Blank shows the file name.
		<br /><code>{info.path}</code>
	</p>
	{#if info.notice}<p class="err" role="alert">{info.notice}</p>{/if}
	<div class="actions">
		<button class="btn" type="button" disabled={busy} onclick={saveAs}>Save as…</button>
		<button class="btn" type="button" disabled={busy} onclick={close}>Close database</button>
		<button class="btn" type="button" disabled={busy} onclick={openFile}>Open database…</button>
		<button class="btn" type="button" disabled={busy} onclick={newFile}>New database…</button>
		<button class="btn" type="button" disabled={busy} onclick={loadSample}>Load Sample…</button>
	</div>
	{#if error}<p class="err" role="alert">{error}</p>{/if}
	<h3>Recent</h3>
	<RecentList entries={recent} {busy} onOpen={openRecent} onRemove={removeRecent} />
</div>

<style>
	.rename {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
	}
	.rename input {
		flex: 1;
		min-width: 200px;
	}
	code {
		word-break: break-all;
	}
	h3 {
		margin: 18px 0 6px;
		font-size: 15px;
	}
</style>
