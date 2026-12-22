import { open, save } from '@tauri-apps/plugin-dialog';
import { commands } from './bindings.ts';
import { busy, withBusy } from './busy.svelte.ts';

// The file dialogs for databases (spec 025). They only pick paths; every
// check (an existing file, a missing folder, a file that isn't a database) is
// in the core.

/** Asks which database file to open. `null` when the dialog is cancelled. */
export async function pickDatabaseToOpen(): Promise<string | null> {
	const path = await open({
		multiple: false,
		filters: [
			{ name: 'NeWT database', extensions: ['db', 'sqlite'] },
			{ name: 'All files', extensions: ['*'] }
		]
	});
	return typeof path === 'string' ? path : null;
}

/** Asks for the name of a new database file, starting in NeWT's folder. */
export async function pickDatabaseToCreate(fileName: string): Promise<string | null> {
	const defaultPath = (await commands.suggestedDatabasePath(fileName)) ?? fileName;
	const path = await save({
		defaultPath,
		filters: [{ name: 'NeWT database', extensions: ['db'] }]
	});
	return typeof path === 'string' ? path : null;
}

/** Opens a database, saying so while it takes (an old one is updated first). */
export async function openDatabase(path: string): Promise<void> {
	await withBusy('Opening your database…', async () => {
		busy.message = await commands.databaseOpeningMessage(path);
		await commands.openDatabaseFile(path);
	});
}

export function createDatabase(path: string): Promise<unknown> {
	return withBusy('Creating your database…', () => commands.newDatabaseFile(path));
}

export function loadSampleDatabase(path: string): Promise<unknown> {
	return withBusy('Loading the sample data…', () => commands.loadSampleDatabase(path));
}
