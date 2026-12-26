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
		page.getByRole('heading', { name: 'Your net worth is up 12% over the last year' })
	).toBeVisible();
	await expect(page.getByRole('link', { name: 'Dashboard' })).toHaveAttribute(
		'aria-current',
		'page'
	);
	await expect(page.getByText('301,000.00').first()).toBeVisible();
	await expect(page.getByText('1,234.00 CAD')).toBeVisible();
	// ECharts draws an SVG inside each chart container.
	for (const name of [
		'Assets by type',
		'Net worth over time, stacked by type',
		'Cash over time',
		'Allocation by asset class today'
	]) {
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
	await page.getByText('Show as a table').first().click();
	const rows = page.locator('details').first().locator('tbody tr');
	await expect(rows).toHaveCount(3);
	await page.getByRole('group', { name: 'Time range', exact: true }).getByRole('button', { name: '1Y' }).click();
	await expect(rows).toHaveCount(2);
});

test('hiding two cards in Choose charts removes them and they stay hidden after a reload', async ({
	page
}) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	const cards = page.getByRole('group', { name: 'Trend charts' });
	await expect(cards.getByRole('heading', { name: 'Cash' })).toBeVisible();
	await expect(cards.getByRole('heading', { name: 'Year-over-year growth' })).toBeVisible();
	await page.getByRole('button', { name: 'Choose charts' }).click();
	await page.getByRole('checkbox', { name: /^Cash/ }).uncheck();
	await expect(cards.getByRole('heading', { name: 'Cash' })).toHaveCount(0);
	await page.getByRole('checkbox', { name: /^Year-over-year growth/ }).uncheck();
	await expect(cards.getByRole('heading', { name: 'Year-over-year growth' })).toHaveCount(0);
	await page.getByRole('button', { name: 'Done' }).click();
	await page.reload();
	await expect(cards.getByRole('heading', { name: 'Allocation by class' })).toBeVisible();
	await expect(cards.getByRole('heading', { name: 'Cash' })).toHaveCount(0);
	await expect(cards.getByRole('heading', { name: 'Year-over-year growth' })).toHaveCount(0);
	await page.getByRole('button', { name: 'Choose charts' }).click();
	await expect(page.getByRole('checkbox', { name: /^Cash/ })).not.toBeChecked();
	await expect(page.getByRole('checkbox', { name: /^Assets and appreciation/ })).toBeChecked();
});

test('the arrows wrap round from the last card to the first and back', async ({ page }) => {
	await page.setViewportSize({ width: 900, height: 800 });
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	const row = page.getByRole('group', { name: 'Trend charts' });
	await expect(row.getByRole('heading', { name: 'Cash' })).toBeVisible();
	const left = () => row.evaluate((el) => Math.round(el.scrollLeft));
	const end = await row.evaluate((el) => el.scrollWidth - el.clientWidth);
	expect(end).toBeGreaterThan(0);
	await page.getByRole('button', { name: 'Previous charts' }).click();
	await expect.poll(left).toBeGreaterThanOrEqual(end - 2);
	await page.getByRole('button', { name: 'Next charts' }).click();
	await expect.poll(left).toBeLessThanOrEqual(2);
	// Stepping forward reaches the end, and one more step starts again.
	for (let i = 0; i < 5 && (await left()) < end - 2; i++) {
		const before = await left();
		await page.getByRole('button', { name: 'Next charts' }).click();
		await expect.poll(left).toBeGreaterThan(before);
		await page.waitForTimeout(500);
	}
	expect(await left()).toBeGreaterThanOrEqual(end - 2);
	await page.getByRole('button', { name: 'Next charts' }).click();
	await expect.poll(left).toBeLessThanOrEqual(2);
});

test('a slice or a row of What it is made of opens the accounts of that type', async ({ page }) => {
	await fakeTauri(
		page,
		{},
		core +
			`handlers.accounts_overview = ({ typeName }) => ({ as_of: '2026-12-20', display_currency: 'CAD', open_count: 0,
  net_worth: null, missing_rates: [], sections: [], sorted: [], closed: [], type_names: ['Cash', 'Property'],
  filtered: typeName ? { type_name: typeName, open_count: 0, total: null } : null });`
	);
	await page.goto('/dashboard');
	// The name is a link that stays in the app: a full reload would drop the mark.
	await page.evaluate(() => Object.assign(window, { mark: true }));
	await page.getByRole('cell', { name: 'Property' }).getByRole('link').click();
	await expect(page).toHaveURL(/\/accounts\?type=Property$/);
	expect(await page.evaluate(() => 'mark' in window)).toBe(true);

	await page.goto('/dashboard');
	await page.getByRole('cell', { name: '450,000.00 CAD' }).first().click();
	await expect(page).toHaveURL(/\/accounts\?type=Property$/);
	await page.getByRole('button', { name: 'Show all types, not only Property' }).click();
	await expect(page).toHaveURL(/\/accounts$/);

	// Property is nearly the whole ring, so the point to its right is its slice.
	await page.goto('/dashboard');
	const ring = page.getByRole('img', { name: 'Assets by type' });
	await expect(ring.locator('svg')).toBeVisible();
	const box = (await ring.boundingBox())!;
	const radius = (Math.min(box.width, box.height) / 2) * 0.74;
	await page.mouse.click(box.x + box.width / 2 + radius, box.y + box.height / 2);
	await expect(page).toHaveURL(/\/accounts\?type=Property$/);
});

test('clicking a dashboard chart opens the same chart on Charts', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('img', { name: 'Allocation by asset class today' }).click();
	await expect(page).toHaveURL(/\/charts\?chart=allocation-pie&range=all$/);
	const chart = page.getByRole('img', { name: 'Allocation by asset class today' });
	await expect(chart.locator('svg')).toBeVisible();
	await expect(page.locator('[data-chart="allocation-pie"]')).toBeInViewport({ ratio: 0.9 });
});

test('a range on the Charts tab can be dragged back through history', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/charts');
	const chart = page.getByRole('img', { name: 'Net worth over time, stacked by type' });
	await page.getByRole('group', { name: 'Time range', exact: true }).getByRole('button', { name: '1Y' }).click();
	// The year ends today, in December 2026, so it starts after January 2026.
	await expect(chart.getByText('Sep', { exact: true })).toBeVisible();
	await expect(chart.getByText('2026', { exact: true })).toHaveCount(0);
	await chart.scrollIntoViewIfNeeded();
	const box = (await chart.boundingBox())!;
	await page.mouse.move(box.x + 100, box.y + 100);
	await page.mouse.down();
	await page.mouse.move(box.x + box.width - 50, box.y + 100, { steps: 10 });
	await page.mouse.up();
	await expect(chart.getByText('2026', { exact: true })).toBeVisible();
});

test('picking a range again starts at the latest', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/charts');
	const chart = page.getByRole('img', { name: 'Net worth over time, stacked by type' });
	const ranges = page.getByRole('group', { name: 'Time range', exact: true });
	await ranges.getByRole('button', { name: '1Y' }).click();
	await chart.scrollIntoViewIfNeeded();
	const box = (await chart.boundingBox())!;
	await page.mouse.move(box.x + 100, box.y + 100);
	await page.mouse.down();
	await page.mouse.move(box.x + box.width - 50, box.y + 100, { steps: 10 });
	await page.mouse.up();
	const moved = chart.getByText('2026', { exact: true });
	await expect(moved).toBeVisible();
	await ranges.getByRole('button', { name: 'All' }).click();
	await ranges.getByRole('button', { name: '1Y' }).click();
	await expect(chart.getByText('Sep', { exact: true })).toBeVisible();
	await expect(moved).toHaveCount(0);
});

test('dragging the large chart moves it, and only a click opens Charts', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	const chart = page.getByRole('img', { name: 'Net worth over time, stacked by type' });
	await page.getByRole('group', { name: 'Time range', exact: true }).getByRole('button', { name: '1Y' }).click();
	await expect(chart.getByText('2026', { exact: true })).toHaveCount(0);
	await chart.scrollIntoViewIfNeeded();
	const box = (await chart.boundingBox())!;
	await page.mouse.move(box.x + 100, box.y + 100);
	await page.mouse.down();
	await page.mouse.move(box.x + box.width - 50, box.y + 100, { steps: 10 });
	await page.mouse.up();
	await expect(chart.getByText('2026', { exact: true })).toBeVisible();
	await expect(page).toHaveURL(/dashboard/);
	await page.mouse.click(box.x + 100, box.y + 100);
	await expect(page).toHaveURL(/charts/);
});
