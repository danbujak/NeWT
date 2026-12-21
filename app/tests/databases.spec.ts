import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for spec 021: open the sample from Settings, see the banner on
// every screen, reset it, and go back to your own data. The open file is kept
// in localStorage because opening one starts the app over. All data is made up.
const core = `
const kind = () => localStorage.getItem('kind') ?? 'own';
const info = () => ({
  path: kind() === 'own' ? '/data/NeWT/newt.db' : '/data/NeWT/sample/newt-sample.db',
  name: kind() === 'own' ? 'newt.db' : 'newt-sample.db',
  kind: kind(),
  sample_path: '/data/NeWT/sample/newt-sample.db',
  notice: null
});
handlers.database_info = info;
handlers.open_sample_database = () => { localStorage.setItem('kind', 'sample'); };
handlers.reset_sample_database = () => { localStorage.setItem('reset', 'yes'); };
handlers.use_own_database = () => { localStorage.setItem('kind', 'own'); };
handlers.settings_screen = () => ({ backup_folder: '/data/backups', folder_is_default: true,
  last_backup: null, last_error: null });
handlers.suggested_paths = () => ({ backup: '/data/backups/b.sqlite', json: 'e.json' });
handlers.dashboard_screen = () => { throw { field: null, message: 'no dashboard in this test' }; };
`;

test('try the sample, see the banner, reset it and go back', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/settings');
	await expect(page.getByText(/Open now:\s*Your own data/)).toBeVisible();
	await expect(page.getByRole('button', { name: 'Back up now…' })).toBeVisible();
	await expect(page.getByRole('status', { name: 'Open database' })).toHaveCount(0);

	await page.getByRole('button', { name: 'Open the sample data' }).click();
	// The app starts over on the dashboard, with the banner.
	await expect(page).toHaveURL(/\/dashboard$/);
	await expect(page.getByRole('status', { name: 'Open database' })).toContainText('SAMPLE DATA');

	// The banner follows you to other screens, and Settings hides backups.
	await page.getByRole('link', { name: 'Settings' }).click();
	await expect(page.getByRole('status', { name: 'Open database' })).toContainText('SAMPLE DATA');
	await expect(page.getByRole('button', { name: 'Back up now…' })).toHaveCount(0);
	await page.getByRole('button', { name: 'Reset the sample data' }).click();
	await expect(page).toHaveURL(/\/dashboard$/);
	expect(await page.evaluate(() => localStorage.getItem('reset'))).toBe('yes');

	await page.getByRole('button', { name: 'Back to my data' }).click();
	await expect(page.getByRole('status', { name: 'Open database' })).toHaveCount(0);
});
