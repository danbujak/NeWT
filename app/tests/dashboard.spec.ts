import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow tests for the dashboard (spec 011), against the built UI with faked
// commands and the real ECharts. The fake core returns made-up data and keeps
// the chosen currency and range, so switching changes what the page shows.
const core = `
const amt = (n, c) => ({ amount: String(n), currency: c, text: Number(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) });
state.currency = 'CAD';
const FX = { CAD: 1, USD: 0.8 };
handlers.dashboard_currency = () => state.currency;
handlers.set_dashboard_currency = ({ currency }) => { state.currency = currency; return null; };
handlers.dashboard_screen = ({ range, displayCurrency }) => {
  const c = displayCurrency, k = FX[c];
  const a = (n) => amt(Math.round(n * k), c);
  const all = [['2025-12-01', 250000], ['2026-06-01', 280000], ['2026-12-01', 301000]];
  const pts = (range === '1y' ? all.slice(1) : all).map(([date, n]) => ({
    date, net_worth: a(n), by_type: [a(n * 0.01), a(n * 0.99 + 150000), a(-150000)] }));
  const row = (type_name, category, n, share, in_ring) => ({ type_name, category, value: a(n), share, in_ring });
  return { today: '2026-12-20', display_currency: c, range, has_accounts: true, has_entries: true,
    title: 'Your net worth is up 12% over the last year', last_snapshot: '2026-12-01',
    net_worth: a(301000), since_last_snapshot: a(1234),
    growth: { date: '2026-12-01', since_previous: a(5000), over_year: a(33000), per_month_2y: a(2500), per_month_all_time: null, unavailable: false },
    composition: { assets_total: a(451000), net_worth: a(301000), rows: [
      row('Cash', 'asset', 1000, '0%', true), row('Property', 'asset', 450000, '100%', true), row('Mortgage', 'liability', -150000, null, false)] },
    chart: { types: [{ name: 'Cash', category: 'asset' }, { name: 'Property', category: 'asset' }, { name: 'Mortgage', category: 'liability' }], points: pts, left_out: 0 },
    trends: [{ title: 'Cash', kind: 'line', type_name: 'Cash', summary: { latest: a(1000), change: a(0) },
      points: pts.map((p) => ({ date: p.date, value: a(1000), since: null })) }],
    missing_rates: [], notes: [] };
};
`;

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
		'Cash over time'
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
	await page.getByText('Show as a table').click();
	const rows = page.locator('details tbody tr');
	await expect(rows).toHaveCount(3);
	await page.getByRole('button', { name: '1Y' }).click();
	await expect(rows).toHaveCount(2);
});
