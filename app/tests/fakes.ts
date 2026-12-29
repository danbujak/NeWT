import type { Page } from '@playwright/test';

/**
 * Fake answers for Tauri commands, by command name.
 *
 * The UI tests run the built UI in an ordinary browser, where there is no
 * Tauri process to answer `invoke`. This installs a stand-in before the page
 * loads. A fake is either a value or the source of a function that gets the
 * command's arguments and the fake state (`state`), so a flow can change
 * what later commands return. All data is made up.
 */
export type Fakes = Record<string, unknown>;

export const defaultFakes: Fakes = {
	app_version: '9.9.9',
	type_colours: [],
	database_info: {
		open: true,
		path: '/data/NeWT/databases/Family.db',
		name: 'Family plan',
		notice: null
	},
	recent_databases: [],
	suggested_database_path: '/data/NeWT/databases/Untitled.db',
	startup_message: null,
	database_opening_message: 'Opening your database…',
	dashboard_currency: 'CAD',
	plan_screen: {
		holds: [],
		ended_holds: [],
		to_do: [],
		done: [],
		notes: '',
		accounts: []
	},
	today_rate: { rate: '1.3750', day: 'Dec 18', source: 'Bank of Canada', current: true },
	// The chat (spec 039): every page load ends the core's chat.
	assistant_new_chat: null,
	assistant_status: {
		provider: null,
		api_key: false,
		claude: 'not_installed',
		model: 'claude-opus-5-6',
		models: [],
		prices_date: '2026-12-26'
	},
	assistant_check: {
		provider: null,
		api_key: false,
		claude: 'not_installed',
		model: 'claude-opus-5-6',
		models: [],
		prices_date: '2026-12-26'
	}
};

export async function fakeTauri(page: Page, fakes: Fakes = defaultFakes, script = '') {
	await page.addInitScript(
		({ answers, script }) => {
			const state: Record<string, unknown> = {};
			// `script` defines functions on `handlers`, by command name.
			const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {};
			new Function('handlers', 'state', script)(handlers, state);
			(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
				invoke: async (cmd: string, args: Record<string, unknown>) => {
					if (cmd in handlers) return handlers[cmd](args ?? {});
					if (cmd in answers) return answers[cmd];
					throw new Error(`No fake for command ${cmd}`);
				},
				transformCallback: () => 0
			};
		},
		{ answers: { ...defaultFakes, ...fakes }, script }
	);
}
