import { expect, test } from '@playwright/test';
import { dashboardCore as core } from './dashboardFake';
import { fakeTauri } from './fakes';

// Spec 046: ? opens help at the screen you are on.
test('the help button opens the topic of the current screen', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Help' }).click();
	await expect(page.getByRole('heading', { level: 2, name: 'Dashboard' })).toBeVisible();
	await page.getByRole('navigation', { name: 'Help topics' }).getByRole('link', { name: 'Income' }).click();
	await expect(page.getByRole('heading', { level: 2, name: 'Income' })).toBeVisible();
});
