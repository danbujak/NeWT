import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

test('home page shows the version from the core', async ({ page }) => {
	await fakeTauri(page);
	await page.goto('/');
	await expect(page.getByRole('heading', { name: 'NeWT' })).toBeVisible();
	await expect(page.getByText('Version 9.9.9')).toBeVisible();
});
