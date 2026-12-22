import { open, save } from '@tauri-apps/plugin-dialog';
import { commands } from './bindings.ts';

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
