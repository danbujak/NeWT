import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for the History screen (spec 028): open it from the sidebar,
// select a day's entries, delete them, undo, and see the table follow. The
// core is faked with a small stateful table; all data is made up.
const core = `
const cell = (id, balance, extra) => ({ entry_id: id, balance, changes: [], notes: null, linked_to_snapshot: false, ...extra });
state.deleted = false;
const screenNow = () => ({
  today: '2026-12-20',
  currency: 'CAD',
  accounts: [
    { id: 'a1', name: 'Chequing', institution: 'Example Bank', number_hint: null, currency: 'CAD', closed: false },
    { id: 'a2', name: 'Savings', institution: null, number_hint: null, currency: 'CAD', closed: false }
  ],
  rows: [
    ...(state.deleted ? [] : [{ date: '2026-12-01', snapshot: false, notes: [], net_worth: '1,500.00', settled: false, cells: [[cell('e3', '1,000.00', { changes: [{ text: '0.00', direction: 'same' }] })], [cell('e4', '500.00', { changes: [{ text: '+25.00', direction: 'up' }] })]] }]),
    { date: '2026-11-01', snapshot: true, notes: [], net_worth: '1,475.00', settled: true, cells: [[cell('e1', '1,000.00')], [cell('e2', '500.00')]] }
  ]
});
handlers.history_screen = screenNow;
handlers.check_delete_entries = ({ ids }) => ({ entries: ids.length, dates: 1, accounts: ids.length, linked_to_snapshots: 0, snapshots_changed: [], accounts_emptied: [] });
handlers.delete_entries = ({ ids }) => { state.deleted = true; return ids; };
handlers.restore_entries = ({ ids }) => { state.deleted = false; return ids.length; };
`;

test('open History, delete a day of entries, undo', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/');
	await page.getByRole('link', { name: 'History' }).click();
	await expect(page.getByRole('heading', { name: 'History' })).toBeVisible();
	await expect(page.getByText('2026-12-01')).toBeVisible();

	// The header row and the date column stay in view while scrolling.
	const sticky = (selector: string) =>
		page.locator(selector).first().evaluate((el) => getComputedStyle(el).position);
	expect(await sticky('table.history thead th')).toBe('sticky');
	expect(await sticky('table.history tbody th.date')).toBe('sticky');
	expect(await sticky('table.history tbody td.total')).toBe('sticky');
	await expect(page.getByRole('cell', { name: '1,500.00' })).toBeVisible();

	await expect(page.getByText('+25.00')).toBeVisible();
	await page.getByRole('checkbox', { name: 'Select all entries on 2026-12-01' }).check();
	await expect(page.getByText('2 selected')).toBeVisible();
	await page.getByRole('button', { name: 'Delete selected' }).click();
	await expect(page.getByRole('group', { name: 'Confirm delete' })).toContainText('Delete 2 entries');
	await page.getByRole('button', { name: 'Delete 2 entries' }).click();
	await expect(page.getByRole('status')).toContainText('Deleted 2 entries');
	await expect(page.getByText('2026-12-01')).toHaveCount(0);

	await page.getByRole('button', { name: 'Undo' }).click();
	await expect(page.getByText('2026-12-01')).toBeVisible();
	await expect(page.getByRole('status')).toHaveCount(0);
});
