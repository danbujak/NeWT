import type { Page } from '@playwright/test';

/**
 * Fake answers for Tauri commands, by command name.
 *
 * The UI tests run the built UI in an ordinary browser, where there is no
 * Tauri process to answer `invoke`. This installs a stand-in before the page
 * loads. Later specs add their commands here.
 */
export const defaultFakes: Record<string, unknown> = {
	app_version: '9.9.9'
};

export async function fakeTauri(page: Page, fakes: Record<string, unknown> = defaultFakes) {
	await page.addInitScript((answers) => {
		(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
			invoke: async (cmd: string) => {
				if (cmd in answers) return answers[cmd];
				throw new Error(`No fake for command ${cmd}`);
			},
			transformCallback: () => 0
		};
	}, fakes);
}
