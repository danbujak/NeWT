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
// The hidden cards are kept in localStorage, so they survive a reload as the
// per-computer setting does.
const hiddenCards = () => JSON.parse(localStorage.getItem('hidden') ?? '[]');
handlers.set_dashboard_hidden_charts = ({ hidden }) => { localStorage.setItem('hidden', JSON.stringify(hidden)); return null; };
handlers.dashboard_screen = ({ range, trendsRange, displayCurrency }) => {
  const c = displayCurrency, k = FX[c];
  const a = (n) => amt(Math.round(n * k), c);
  const all = [['2025-12-01', 250000], ['2026-06-01', 280000], ['2026-12-01', 301000]];
  const pts = (range === '1y' ? all.slice(1) : all).map(([date, n]) => ({
    date, net_worth: a(n), by_type: [a(n * 0.01), a(n * 0.99 + 150000), a(-150000)] }));
  const row = (type_name, category, n, share, in_ring) => ({ type_name, category, value: a(n), share, in_ring });
  return { today: '2026-12-20', display_currency: c, range, trends_range: trendsRange, has_accounts: true, has_entries: true,
    title: 'Your net worth is up 12% over the last year', last_snapshot: '2026-12-01',
    net_worth: a(301000), since_last_snapshot: a(1234),
    growth: { date: '2026-12-01', since_previous: a(5000), over_year: a(33000), per_month_2y: a(2500), per_month_all_time: null, unavailable: false },
    composition: { assets_total: a(451000), net_worth: a(301000), rows: [
      row('Cash', 'asset', 1000, '0%', true), row('Property', 'asset', 450000, '100%', true), row('Mortgage', 'liability', -150000, null, false)] },
    chart: { types: [{ name: 'Cash', category: 'asset' }, { name: 'Property', category: 'asset' }, { name: 'Mortgage', category: 'liability' }], points: pts, left_out: 0 },
    trends: [{ key: 'type:cash', title: 'Cash', kind: 'line', type_name: 'Cash', latest: a(1000),
      points: (trendsRange === '1y' ? all.slice(1) : all).map(([date]) => ({ date, value: a(1000), since: null })) }].filter((t) => !hiddenCards().includes(t.key)),
    extra_charts: {
      yoy: hiddenCards().includes('yoy') ? null : { summary: '12.3% over the year before the last snapshot',
        bars: pts.map((p) => ({ date: p.date, percent: '5.0', text: '+5.0%', change: a(1000), positive: true })) },
      appreciation: null,
      allocation_pie: { currency: c, total: a(451000), excluded: null, missing_rate: null, slices: [
        { label: 'Equities', amount: a(300000), share: '0.66', share_text: '66.5%', color_index: 0 },
        { label: 'Cash', amount: a(151000), share: '0.33', share_text: '33.5%', color_index: 2 }] },
      allocation_time: null },
    chart_choices: [
      { key: 'type:cash', title: 'Cash', shown: !hiddenCards().includes('type:cash'), has_data: true },
      { key: 'yoy', title: 'Year-over-year growth', shown: !hiddenCards().includes('yoy'), has_data: true },
      { key: 'appreciation', title: 'Assets and appreciation', shown: true, has_data: false },
      { key: 'allocation-pie', title: 'Allocation by class', shown: true, has_data: true }],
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
