import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for spec 025: load the sample into a new file, rename it, save it
// under another name, and reopen the first from the recent list. The core is
// faked; its state lives in localStorage because opening a file starts the app
// over. All data is made up.
const core = `
const get = () => JSON.parse(localStorage.getItem('db') ?? '{"path":"/data/Family.db","name":"Family plan"}');
const set = (db) => localStorage.setItem('db', JSON.stringify(db));
const recent = () => JSON.parse(localStorage.getItem('recent') ?? '[{"path":"/data/Family.db","name":"Family plan","exists":true}]');
const remember = (db) => localStorage.setItem('recent', JSON.stringify(
  [{ ...db, exists: true }, ...recent().filter((r) => r.path !== db.path)]));
handlers.database_info = () => localStorage.getItem('closed') ? { open: false, path: '', name: '', notice: null } : { open: true, ...get(), notice: null };
handlers.close_database = () => { localStorage.setItem('closed', 'yes'); };
handlers.recent_databases = recent;
handlers.suggested_database_path = (a) => '/data/' + a.fileName;
handlers.load_sample_database = (a) => { localStorage.removeItem('closed'); const db = { path: a.path, name: 'Sample' }; set(db); remember(db); };
handlers.rename_database = (a) => { const db = { ...get(), name: a.name.trim() }; set(db); remember(db); return db.name; };
handlers.save_database_as = (a) => { const db = { ...get(), path: a.path }; set(db); remember(db); };
handlers.open_database_file = (a) => { localStorage.removeItem('closed'); const r = recent().find((r) => r.path === a.path); set({ path: r.path, name: r.name }); remember(r); };
handlers['plugin:dialog|save'] = () => {
  const n = Number(localStorage.getItem('saves') ?? '0');
  localStorage.setItem('saves', String(n + 1));
  return ['/data/Sample.db', '/data/Practice.db'][n];
};
handlers.settings_screen = () => ({ backup_folder: '/data/backups', folder_is_default: true,
  last_backup: null, last_error: null });
handlers.suggested_paths = () => ({ backup: '/data/backups/b.sqlite', json: 'e.json' });
handlers.dashboard_screen = () => { throw { field: null, message: 'no dashboard in this test' }; };
`;

test('load the sample, rename it, save as, and reopen from recent', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/settings');
	await expect(page.getByLabel('Name')).toHaveValue('Family plan');
	await expect(page.getByRole('list', { name: 'Recent databases' })).toContainText('Family.db');

	// The sample is an ordinary database: same card, same buttons, no banner.
	await page.getByRole('button', { name: 'Load Sample…' }).click();
	await expect(page).toHaveURL(/\/dashboard$/);
	await page.goto('/settings');
	await expect(page.getByLabel('Name')).toHaveValue('Sample');
	await expect(page.getByText(/made-up numbers/)).toHaveCount(0);

	await page.getByLabel('Name').fill('Practice');
	await page.getByRole('button', { name: 'Rename' }).click();
	await expect(page.getByRole('status')).toHaveText('Renamed.');

	await page.getByRole('button', { name: 'Save as…' }).click();
	await expect(page).toHaveURL(/\/dashboard$/);

	// Close: the start screen lists both, and data routes send you back to it.
	await page.goto('/settings');
	await page.getByRole('main').getByRole('button', { name: 'Close database' }).click();
	await expect(page.getByText('No database is open')).toBeVisible();
	await page.goto('/accounts');
	await expect(page).toHaveURL(/\/$/);
	await expect(page.getByRole('list', { name: 'Recent databases' })).toContainText('Practice');
	await expect(page.getByRole('list', { name: 'Recent databases' })).toContainText('Family plan');

	await page.getByRole('button', { name: 'Open Family plan' }).click();
	await expect(page).toHaveURL(/\/dashboard$/);
	await expect(page.getByLabel('Open database')).toHaveText('Family plan');
	await page.goto('/settings');
	await expect(page.getByLabel('Name')).toHaveValue('Family plan');
});
