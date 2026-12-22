<script lang="ts">
	import { commands, type RecentEntry } from './bindings.ts';
	import { screenError } from './api.ts';
	import {
		createDatabase,
		loadSampleDatabase,
		openDatabase,
		pickDatabaseToCreate,
		pickDatabaseToOpen
	} from './databaseFiles.ts';
	import RecentList from './RecentList.svelte';

	// Spec 025: shown when no database is open. Pick a recent one, open or
	// make one, or load the sample. The dialogs only pick paths; every check is
	// in the core.
	let { notice = null }: { notice?: string | null } = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);
	let recent = $state<RecentEntry[]>([]);

	async function loadRecent() {
		try {
			recent = await commands.recentDatabases();
		} catch (e) {
			error = screenError(e).message;
		}
	}
	loadRecent();

	/** Runs one action; on success the app starts on the dashboard. */
	async function run(action: () => Promise<boolean>) {
		busy = true;
		error = null;
		try {
			if (await action()) window.location.assign('/dashboard');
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
</script>

<h1>Ne<span>W</span>T</h1>
<div class="card">
	<h2>No database is open</h2>
	{#if notice}<p class="err" role="alert">{notice}</p>{/if}
	<div class="actions">
		<button class="btn pri" type="button" disabled={busy} onclick={openFile}
			>Open database…</button
		>
		<button class="btn" type="button" disabled={busy} onclick={newFile}>New database…</button>
		<button class="btn" type="button" disabled={busy} onclick={loadSample}>Load Sample…</button>
	</div>
	{#if error}<p class="err" role="alert">{error}</p>{/if}
	<h3>Recent</h3>
	<RecentList entries={recent} {busy} onOpen={openRecent} onRemove={removeRecent} />
</div>

<style>
	h1 {
		font-size: 34px;
		letter-spacing: -0.02em;
	}
	h1 span {
		color: var(--accent);
	}
	h3 {
		margin: 18px 0 6px;
		font-size: 15px;
	}
</style>
