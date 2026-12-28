import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for the allocation tab (spec 022), against the built UI with
// faked commands. The fake core returns made-up data and keeps the chosen
// currency, so switching changes what the page shows.
const core = `
const amt = (n, c) => ({ amount: String(n), currency: c, text: Number(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) });
state.currency = 'CAD';
const FX = { CAD: 1, USD: 0.8 };
handlers.dashboard_currency = () => state.currency;
handlers.set_dashboard_currency = ({ currency }) => { state.currency = currency; return null; };
handlers.allocation_screen = ({ date, displayCurrency }) => {
  const c = displayCurrency, k = FX[c];
  const a = (n) => amt(Math.round(n * k), c);
  const past = date === '2026-09-30';
  const line = (label, depth, parent, n, share) => ({ label, depth, parent_label: parent, amount: a(n), share: String(share / 100), share_text: share.toFixed(1) + '%',
    parts: [{ account_id: 'a1', account: 'Brokerage', holding: null, amount: a(n) }] });
  const rows = past
    ? [line('Cash', 0, null, 1000, 100)]
    : [line('Equities', 0, null, 700, 70), line('US equity', 1, 'Equities', 700, 100), line('Cash', 0, null, 300, 30)];
  return { date: date || '2026-12-20', is_today: !past, currency: c,
    dates: [{ value: '', label: 'Today' }, { value: '2026-09-30', label: '2026-09-30' }],
    net_worth: a(1000), missing_rate: null, rows, has_unclassified: false, targets: null, target_sets: [], has_untargeted_value: false };
};
`;

test('open Allocation, pick a snapshot, switch currency', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Allocation' }).click();
	await expect(page).toHaveURL(/\/allocation$/);
	await expect(page.getByText('Net worth today')).toContainText('1,000.00 CAD');
	await expect(page.getByRole('cell', { name: 'Equities', exact: true })).toBeVisible();
	await expect(page.getByRole('cell', { name: 'US equity' })).toBeVisible();

	await page.getByRole('button', { name: 'Equities', exact: true }).click();
	await expect(page.getByRole('link', { name: 'Brokerage' })).toHaveAttribute('href', '/accounts/a1');

	await page.getByRole('combobox', { name: 'Date' }).selectOption('2026-09-30');
	await expect(page.getByText('Net worth on 2026-09-30')).toBeVisible();
	await expect(page.getByRole('cell', { name: 'Equities', exact: true })).toHaveCount(0);
	await expect(page.getByRole('cell', { name: 'Cash' })).toBeVisible();

	await page.getByRole('button', { name: 'USD' }).click();
	await expect(page.getByText('Net worth on 2026-09-30')).toContainText('800.00 USD');
});
