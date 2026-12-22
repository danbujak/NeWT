import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Spec 025, "While NeWT is busy". The core is faked; all data is made up.
test('the start says what is happening, then shows the app', async ({ page }) => {
	await fakeTauri(
		page,
		{},
		`
let asked = 0;
handlers.startup_message = () => ++asked < 8 ? 'Updating your database. This happens once.' : null;
handlers.settings_screen = () => ({ backup_folder: '/data/backups', folder_is_default: true,
  last_backup: null, last_error: null });
handlers.suggested_paths = () => ({ backup: '/data/backups/b.sqlite', json: 'e.json' });
`
	);
	await page.goto('/settings');
	await expect(page.getByRole('status')).toHaveText('Updating your database. This happens once.');
	await expect(page.getByRole('heading', { name: 'Settings' })).toBeVisible();
	await expect(page.getByRole('status')).toHaveCount(0);
});

test('a slow backup blocks the screen until it is done', async ({ page }) => {
	await fakeTauri(
		page,
		{},
		`
handlers.settings_screen = () => ({ backup_folder: '/data/backups', folder_is_default: true,
  last_backup: null, last_error: null });
handlers.suggested_paths = () => ({ backup: '/data/backups/b.sqlite', json: 'e.json' });
handlers['plugin:dialog|save'] = () => '/data/b.sqlite';
handlers.back_up_now = (a) => new Promise((done) => setTimeout(() => done(a.path), 1500));
`
	);
	await page.goto('/settings');
	await page.getByRole('button', { name: 'Back up now…' }).click();
	const message = page.getByRole('status').filter({ hasText: 'Backing up…' });
	await expect(message).toBeVisible();
	await expect(page.locator('[inert]')).toHaveCount(1);
	await expect(page.getByText('Backed up to /data/b.sqlite')).toBeVisible();
	await expect(message).toHaveCount(0);
	await expect(page.locator('[inert]')).toHaveCount(0);
});

for (const open of [true, false]) {
	test(`after the start at / with a database ${open ? 'open' : 'closed'}`, async ({ page }) => {
		await fakeTauri(
			page,
			{},
			`
let asked = 0;
handlers.startup_message = () => ++asked < 5 ? 'Opening your database…' : null;
handlers.database_info = () => (${open}
  ? { open: true, path: '/data/Family.db', name: 'Family plan', notice: null }
  : { open: false, path: '', name: '', notice: "Couldn't open /data/Family.db: gone" });
handlers.dashboard_screen = () => { throw { field: null, message: 'no dashboard here' }; };
`
		);
		await page.goto('/');
		await expect(page.getByRole('status')).toHaveText('Opening your database…');
		if (open) {
			await expect(page).toHaveURL(/\/dashboard$/);
		} else {
			await expect(page.getByText('No database is open')).toBeVisible();
			await expect(page.getByRole('alert')).toContainText("Couldn't open /data/Family.db");
		}
	});
}
