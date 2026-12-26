<script lang="ts">
	import { open, save } from '@tauri-apps/plugin-dialog';
	import {
		commands,
		type RestorePreview,
		type SettingsScreen,
		type SuggestedPaths
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { refreshDatabase } from './databaseInfo.svelte.ts';
	import { withBusy } from './busy.svelte.ts';
	import AssistantSettings from './AssistantSettings.svelte';
	import { newChat } from './assistant.svelte.ts';

	// Settings (spec 008): the backup folder, the daily backup's status, back
	// up now, restore and export. The system dialogs only collect paths; every
	// rule (names, checks, formats) is in the core.

	let screen = $state<SettingsScreen | null>(null);
	let paths = $state<SuggestedPaths | null>(null);
	let loadError = $state<string | null>(null);
	let folderError = $state<string | null>(null);
	/** What each action last did: the path written, or the error. */
	let outcome = $state<{ text: string; failed: boolean } | null>(null);
	let busy = $state<string | null>(null);
	/** A picked backup, shown next to the current data until confirmed. */
	let preview = $state<{ path: string; summary: RestorePreview } | null>(null);

	load();

	const version = commands.appVersion();

	async function load() {
		try {
			[screen, paths] = await Promise.all([commands.settingsScreen(), commands.suggestedPaths()]);
			loadError = null;
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	/** Runs one action with its button disabled, and shows what it did. */
	async function run(name: string, action: () => Promise<string | null>) {
		busy = name;
		try {
			const text = await action();
			if (text !== null) outcome = { text, failed: false };
		} catch (e) {
			outcome = { text: screenError(e).message, failed: true };
		} finally {
			busy = null;
		}
	}

	async function changeFolder() {
		busy = 'folder';
		try {
			const picked = await open({ directory: true, defaultPath: screen?.backup_folder });
			if (typeof picked !== 'string') return;
			await commands.setBackupFolder(picked);
			folderError = null;
			await load();
		} catch (e) {
			folderError = screenError(e).message;
		} finally {
			busy = null;
		}
	}

	async function useDefault() {
		busy = 'folder';
		try {
			await commands.setBackupFolder(null);
			folderError = null;
			await load();
		} catch (e) {
			folderError = screenError(e).message;
		} finally {
			busy = null;
		}
	}

	const backUpNow = () =>
		run('backup', async () => {
			const path = await save({
				defaultPath: paths?.backup,
				filters: [{ name: 'NeWT backup', extensions: ['sqlite'] }]
			});
			if (typeof path !== 'string') return null;
			return `Backed up to ${await withBusy('Backing up…', () => commands.backUpNow(path))}`;
		});

	const pickBackup = () =>
		run('inspect', async () => {
			const path = await open({
				multiple: false,
				filters: [
					{ name: 'NeWT backup', extensions: ['sqlite'] },
					{ name: 'All files', extensions: ['*'] }
				]
			});
			if (typeof path !== 'string') return null;
			const summary = await withBusy('Checking the backup…', () => commands.inspectBackup(path));
			preview = { path, summary };
			outcome = null;
			return null;
		});

	const restore = () =>
		run('restore', async () => {
			if (!preview) return null;
			const from = preview.path;
			const safety = await withBusy('Restoring your backup…', () =>
				commands.restoreBackup(from)
			);
			preview = null;
			// The chat was about the data that has just been replaced.
			await newChat();
			await load();
			// A restore can bring back another database name.
			await refreshDatabase().catch(() => null);
			return `Restored. A copy of your previous data is in ${safety}`;
		});

	const exportJson = () =>
		run('json', async () => {
			const path = await save({
				defaultPath: paths?.json,
				filters: [{ name: 'JSON', extensions: ['json'] }]
			});
			if (typeof path !== 'string') return null;
			return `Exported to ${await withBusy('Exporting…', () => commands.exportJson(path))}`;
		});

	const exportCsv = () =>
		run('csv', async () => {
			const parent = await open({ directory: true });
			if (typeof parent !== 'string') return null;
			return `Exported to ${await withBusy('Exporting…', () => commands.exportCsv(parent))}`;
		});
</script>

<h1>Settings</h1>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}

{#if screen || loadError}
	<div class="card">
		<h2>Backup and export</h2>

		{#if screen}

		<p>
			<b>Backup folder:</b>
			<code>{screen.backup_folder}</code>
			{#if screen.folder_is_default}<span class="muted">(default)</span>{/if}
		</p>
		<div class="actions">
			<button class="btn" type="button" disabled={busy === 'folder'} onclick={changeFolder}
				>Change folder…</button
			>
			{#if !screen.folder_is_default}
				<button class="btn" type="button" disabled={busy === 'folder'} onclick={useDefault}
					>Use default</button
				>
			{/if}
		</div>
		{#if folderError}<p class="err" role="alert">{folderError}</p>{/if}

		<p>
			<b>Daily backup:</b>
			{#if screen.last_backup}Last backup: {screen.last_backup}{:else}No backup yet{/if}
		</p>
		{#if screen.last_error}
			<p class="err" role="alert">The last daily backup failed: {screen.last_error}</p>
		{/if}
		{/if}

		<div class="actions">
			{#if screen}
				<button class="btn pri" type="button" disabled={busy === 'backup'} onclick={backUpNow}
					>Back up now…</button
				>
			{/if}
			<button class="btn" type="button" disabled={busy === 'inspect'} onclick={pickBackup}
				>Restore from backup…</button
			>
			{#if screen}
				<button class="btn" type="button" disabled={busy === 'json'} onclick={exportJson}
					>Export to JSON…</button
				>
				<button class="btn" type="button" disabled={busy === 'csv'} onclick={exportCsv}
					>Export to CSV…</button
				>
			{/if}
		</div>

		{#if outcome}
			<p class={outcome.failed ? 'err' : 'ok'} role={outcome.failed ? 'alert' : 'status'}>
				{outcome.text}
			</p>
			{#if !outcome.failed && outcome.text.startsWith('Restored')}
				<p><a href="/accounts">Go to Accounts</a></p>
			{/if}
		{/if}

		{#if preview}
			<section class="preview" aria-label="Restore preview">
				<h3>Restore this backup?</h3>
				<table>
					<thead><tr><th></th><th>This backup</th><th>Current data</th></tr></thead>
					<tbody>
						<tr>
							<th scope="row">Newest change</th>
							<td>{preview.summary.backup.newest_change ?? 'none'}</td>
							<td>{preview.summary.current.newest_change ?? 'none'}</td>
						</tr>
						<tr>
							<th scope="row">Accounts</th>
							<td>{preview.summary.backup.accounts}</td>
							<td>{preview.summary.current.accounts}</td>
						</tr>
						<tr>
							<th scope="row">Entries</th>
							<td>{preview.summary.backup.entries}</td>
							<td>{preview.summary.current.entries}</td>
						</tr>
						<tr>
							<th scope="row">Check-ins</th>
							<td>{preview.summary.backup.checkins}</td>
							<td>{preview.summary.current.checkins}</td>
						</tr>
					</tbody>
				</table>
				<p>
					Replaces all current data. A copy is saved first to {preview.summary.safety_folder}.
				</p>
				<div class="actions">
					<button class="btn danger" type="button" disabled={busy === 'restore'} onclick={restore}
						>Restore</button
					>
					<button class="btn cancel" type="button" onclick={() => (preview = null)}>Cancel</button>
				</div>
			</section>
		{/if}
	</div>
{/if}
{#if screen}
	<AssistantSettings />
{/if}
{#if screen || loadError}
	<div class="card">
		<h2>Lists</h2>
		
		<p><a href="/settings/lists">Edit lists</a></p>
	</div>
	<div class="card">
		<h2>Securities and asset classes</h2>
		
		<p><a href="/settings/securities">Edit securities and classes</a></p>
	</div>
{/if}

<p class="muted">
	{#await version then value}
		NeWT {value}
	{:catch}
		<!-- The screen's own alert says the core can't be reached. -->
	{/await}
</p>

<style>
	.ok {
		color: var(--accent-dark, #0b6b3a);
	}
	.preview {
		margin-top: 16px;
		border-top: 1px solid var(--line);
		padding-top: 12px;
	}
	code {
		word-break: break-all;
	}
</style>
