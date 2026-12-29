import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for the Snapshots screen (spec 014): open it from the sidebar,
// edit a snapshot's notes and delete another. The core is faked with a small
// stateful list; all data is made up.
const core = `
state.rows = [
  { id: 'c3', date: '2026-12-01', notes: null, net_worth: { amount: '302550', currency: 'CAD', text: '302,550.00' }, change: { amount: '250', currency: 'CAD', text: '+250.00' }, category_changes: [{ amount: '250', currency: 'CAD', text: '+250.00' }], linked_balances: 0, date_locked: false, year_end: true, history_notes: [], growth: { avg_monthly: null, yoy_change: null, yoy: { value: '8.5', text: '+8.5%' }, avg_monthly_2y: null, current_monthly: null } },
  { id: 'c2', date: '2026-09-30', notes: null, net_worth: { amount: '302300', currency: 'CAD', text: '302,300.00' }, change: null, category_changes: [], linked_balances: 2, date_locked: true, year_end: false, history_notes: [], growth: { avg_monthly: null, yoy_change: null, yoy: null, avg_monthly_2y: null, current_monthly: null } }
];
const screenNow = () => ({ display_currency: 'CAD', today: '2026-12-20', missing_rates: [], categories: ['Cash'], rows: state.rows });
handlers.snapshots_screen = screenNow;
handlers.update_snapshot = ({ input }) => {
  const row = state.rows.find((r) => r.id === input.id);
  row.notes = input.notes || null;
  return screenNow();
};
handlers.delete_snapshot = ({ id }) => {
  state.rows = state.rows.filter((r) => r.id !== id);
  return screenNow();
};
handlers.why_screen = ({ from, to }) => ({
  display_currency: 'CAD', today: '2026-12-20', from, to, from_choices: [from], to_choices: ['2026-12-20', to],
  start: { amount: '302300', currency: 'CAD', text: '302,300.00' }, end: { amount: '302550', currency: 'CAD', text: '302,550.00' },
  change: { amount: '250', currency: 'CAD', text: '+250.00' }, start_at: '0', end_at: '100', ticks: [], note: null,
  causes: [{ label: 'Money in and out', detail: 'Pay, less spending', amount: { amount: '250', currency: 'CAD', text: '+250.00' }, estimated: false, bar_left: '0', bar_width: '100', bar_from: '0', bar_to: '100', accounts: [{ id: 'a', name: 'Chequing', amount: { amount: '250', currency: 'CAD', text: '+250.00' } }] }]
});
`;

test('open Snapshots, add a note, delete a snapshot', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/');
	await page.getByRole('link', { name: 'Snapshots' }).click();
	await expect(page.getByRole('heading', { name: 'Snapshots' })).toBeVisible();
	await expect(page.getByRole('row')).toHaveCount(3);

	const newest = page.getByRole('row').filter({ hasText: '2026-12-01' });
	await newest.getByRole('button', { name: 'Edit' }).click();
	await page.getByLabel('Notes').fill('year end');
	await page.getByRole('button', { name: 'Save' }).click();
	await expect(page.getByRole('row').filter({ hasText: '2026-12-01' })).toContainText('year end');

	const oldest = page.getByRole('row').filter({ hasText: '2026-09-30' });
	await oldest.getByRole('button', { name: 'Delete' }).click();
	const confirm = page.getByRole('row', { name: 'Confirm delete' });
	await expect(confirm).toContainText('Importing again restores it.');
	await confirm.getByRole('button', { name: 'Delete' }).click();
	await expect(page.getByRole('row')).toHaveCount(2);
	await expect(page.getByText('2026-09-30')).toHaveCount(0);
});

test('a change opens why it changed', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/snapshots');
	await page.getByRole('link', { name: 'Why it changed by 2026-12-01' }).click();
	await expect(page.getByRole('heading', { name: 'Why it changed' })).toBeVisible();
	await expect(page.getByLabel('From')).toHaveValue('2026-09-30');
	await page.getByText('Money in and out', { exact: true }).click();
	await expect(page.getByRole('link', { name: 'Chequing' })).toBeVisible();
});
