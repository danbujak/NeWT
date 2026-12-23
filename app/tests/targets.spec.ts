import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for setting allocation targets (spec 023), against the built UI
// with faked commands. The fake core keeps the saved sets in `state`, so
// saving and deleting change what the table shows. Made-up data.
const core = `
const amt = (n) => ({ amount: String(n), currency: 'CAD', text: Number(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) });
state.sets = [{ id: 'set-1', effective_on: '2026-01-01', notes: null, summary: 'Equities 50%, Cash 50%', eq: 50, cash: 50 }];
handlers.dashboard_currency = () => 'CAD';
const inForce = (date) => state.sets.filter((s) => s.effective_on <= date).sort((a, b) => b.effective_on.localeCompare(a.effective_on))[0];
handlers.allocation_screen = ({ date }) => {
  const on = date || '2026-12-20';
  const set = inForce(on);
  const line = (label, n, share, target) => ({ label, depth: 0, parent_label: null, amount: amt(n), share: String(share / 100), share_text: share.toFixed(1) + '%', parts: [],
    target_share_text: set ? target(set) + '.0%' : null,
    to_move: set ? amt(Math.round(1000 * target(set) / 100 - n)) : null });
  const sets = [...state.sets].sort((a, b) => b.effective_on.localeCompare(a.effective_on));
  return { date: on, is_today: !date, currency: 'CAD',
    dates: [{ value: '', label: 'Today' }, { value: '2026-09-30', label: '2026-09-30' }],
    net_worth: amt(1000), missing_rate: null, has_unclassified: false,
    rows: [line('Equities', 700, 70, (s) => s.eq), line('Cash', 300, 30, (s) => s.cash)],
    targets: set ? { effective_on: set.effective_on, notes: set.notes } : null,
    target_sets: sets.map((s, i) => ({ id: s.id, effective_on: s.effective_on, notes: s.notes, summary: s.summary, in_force_today: i === 0 })),
    has_untargeted_value: false };
};
const check = (shares) => {
  const total = shares.reduce((n, s) => n + (Number(s.percent) || 0), 0);
  return { groups: [{ label: 'Top level', total_text: total.toFixed(1) + '%', ok: total === 100, problem: null }], row_errors: [], ok: total === 100 };
};
const classes = [{ class_id: 'eq', name: 'Equities', depth: 0, percent: '50' }, { class_id: 'cash', name: 'Cash', depth: 0, percent: '50' }];
handlers.target_editor = ({ effectiveOn }) => ({ effective_on: effectiveOn || '2026-12-20', editing_id: null, notes: null, classes, check: check(classes) });
handlers.check_targets = ({ input }) => check(input.shares);
handlers.save_targets = ({ input }) => {
  const get = (id) => Number(input.shares.find((s) => s.class_id === id).percent);
  state.sets.push({ id: 'set-2', effective_on: input.effective_on, notes: input.notes, summary: 'Equities ' + get('eq') + '%, Cash ' + get('cash') + '%', eq: get('eq'), cash: get('cash') });
  return 'set-2';
};
handlers.delete_targets = ({ id }) => { state.sets = state.sets.filter((s) => s.id !== id); return null; };
`;

test('set targets, compare a past snapshot, delete the new set', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/allocation');
	await expect(page.getByText('Targets in force: set of 2026-01-01')).toBeVisible();
	await expect(page.getByRole('cell', { name: '+200.00 CAD' })).toBeVisible();

	await page.getByRole('button', { name: 'Set targets' }).click();
	await page.getByLabel('Equities').fill('60');
	await page.getByLabel('Cash').fill('30');
	await expect(page.getByRole('list', { name: 'Totals' })).toContainText('must be 100%');
	await page.getByLabel('Cash').fill('40');
	await expect(page.getByRole('list', { name: 'Totals' })).toContainText('OK');
	await page.getByRole('button', { name: 'Save' }).click();

	await expect(page.getByText('Targets in force: set of 2026-12-20')).toBeVisible();
	await expect(page.getByRole('cell', { name: '60.0%', exact: true })).toBeVisible();
	await expect(page.getByRole('heading', { name: 'Target history' })).toBeVisible();

	await page.getByRole('combobox', { name: 'Date' }).selectOption('2026-09-30');
	await expect(page.getByText('Targets in force: set of 2026-01-01')).toBeVisible();

	await page.getByRole('combobox', { name: 'Date' }).selectOption('');
	await page.getByRole('button', { name: 'Delete the targets of 2026-12-20' }).click();
	await page.getByRole('button', { name: 'Delete', exact: true }).click();
	await expect(page.getByText('Targets in force: set of 2026-01-01')).toBeVisible();
	await expect(page.getByText('Delete the targets from')).toHaveCount(0);
});
