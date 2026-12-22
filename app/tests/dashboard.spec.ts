import { expect, test } from '@playwright/test';
import { dashboardCore as core } from './dashboardFake';
import { fakeTauri } from './fakes';

// Flow tests for the dashboard (spec 011), against the built UI with faked
// commands and the real ECharts. The fake core returns made-up data and keeps
// the chosen currency and range, so switching changes what the page shows.
test('the app opens on the dashboard, with every chart drawn', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/');
	await expect(page).toHaveURL(/\/dashboard$/);
	await expect(
		page.getByRole('heading', {
			name: 'Your net worth is up 12% over the last year'
		})
	).toBeVisible();
	await expect(page.getByRole('link', { name: 'Dashboard' })).toHaveAttribute(
		'aria-current',
		'page'
	);
	await expect(page.getByText('301,000.00').first()).toBeVisible();
	await expect(page.getByText('1,234.00 CAD')).toBeVisible();
	// ECharts draws an SVG inside each chart container.
	for (const name of ['Assets by type', 'Net worth over time, stacked by type', 'Cash over time']) {
		await expect(page.getByRole('img', { name }).locator('svg')).toBeVisible();
	}
});

test('switching to USD and back changes every amount', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await expect(page.getByText('301,000.00').first()).toBeVisible();
	await page.getByRole('button', { name: 'USD' }).click();
	await expect(page.getByText('240,800.00').first()).toBeVisible();
	await expect(page.getByText('987.00 USD')).toBeVisible();
	await page.getByRole('button', { name: 'CAD' }).click();
	await expect(page.getByText('301,000.00').first()).toBeVisible();
});

test('the 1Y range has fewer rows in the table', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByText('Show as a table').click();
	const rows = page.locator('details tbody tr');
	await expect(rows).toHaveCount(3);
	await page.getByRole('button', { name: '1Y' }).click();
	await expect(rows).toHaveCount(2);
});
