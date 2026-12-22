import { commands, type DatabaseInfo } from './bindings.ts';

/**
 * The open database as the screens show it (spec 025): its name in the
 * sidebar, the window title and Settings. `refreshDatabase` reads it again
 * after a rename, so every place that shows the name follows.
 */
export const database = $state<{ info: DatabaseInfo | null }>({ info: null });

export async function refreshDatabase(): Promise<DatabaseInfo> {
	const info = await commands.databaseInfo();
	database.info = info;
	return info;
}
