import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow tests for the accounts screens (spec 007), against the built UI with
// faked commands. The fake core below keeps one made-up account and its
// entries in memory, so saving an entry shows up on the account screen.
const core = `
// Amounts stay strings, as everywhere in the UI: the fake echoes what was typed.
const amount = (text, c) => ({ amount: text.replace(/,/g, ''), currency: c, text });
state.entries = [
  { id: 'ent-1', date: '2026-09-30', balances: [{ kind: 'cash', amount: amount('1,000.00', 'CAD') }],
    total: amount('1,000.00', 'CAD'), ownership_percent: '100', share: amount('1,000.00', 'CAD'), book_value: null, appreciation: null, notes: null, holdings: [] }
];
const account = { id: 'acc-1', name: 'Example Chequing', number_hint: null, type_name: 'Cash', category: 'asset',
  institution: 'Example Bank', tax_treatment: null, group: null, currency: 'CAD', ownership_percent: '100',
  closed_on: null, has_entries: true, first_entry_on: null, updated_today: false, updated_this_week: false, inline_editable: true, edit_amount: '1000' };
handlers.accounts_overview = () => {
  const latest = state.entries[0];
  return { as_of: '2026-12-20', display_currency: 'CAD', open_count: 1, net_worth: latest.share, missing_rates: [],
    sections: [{ title: 'Cash', type_name: 'Cash', total: latest.share, subsections: [{ title: 'Example Bank', total: null,
      accounts: [{ ...account, balance: latest.total, share: latest.share, updated_on: latest.date }] }] }] };
};
handlers.account_detail = () => ({ id: 'acc-1', name: 'Example Chequing', institution: 'Example Bank', type_name: 'Cash',
  category: 'asset', tax_treatment: null, group: null, currency: 'CAD', default_ownership_percent: '100', credit_limit: null,
  number_hint: null, opened_on: null, closed_on: null, notes: null, display_currency: 'CAD', today: '2026-12-20',
  missing_rates: [], asset_class: 'Cash', holdings_classed: false, entries: state.entries });
handlers.account_chart = () => ({ currency: 'CAD', owed: false, has_book_value: false, points: [] });
handlers.form_choices = () => ({ types: [{ id: 't-cash', name: 'Cash', category: 'asset', default_class_label: '' }], tax_treatments: [], groups: [],
  currencies: ['CAD', 'USD'], part_kinds: ['cash', 'invested', 'other'], classes: [] });
handlers.entry_form = () => ({ input: { id: '', account_id: 'acc-1', date: '2026-12-20', ownership: '100', book_value: '',
  notes: '', balances: [{ kind: 'cash', currency: 'CAD', amount: '' }], holdings: [] }, book_value_allowed: true,
  account_name: 'Example Chequing', account_currency: 'CAD', mode: 'balance', can_use_holdings: false, security_choices: [], default_balances: [] });
handlers.save_entry = ({ input }) => {
  if (input.balances.some((p) => p.amount.trim() === '')) throw { field: 'balances.0.amount', message: 'enter an amount' };
  const n = input.balances[0].amount.trim();
  state.entries.unshift({ id: 'ent-2', date: input.date, balances: [{ kind: 'cash', amount: amount(n, 'CAD') }],
    total: amount(n, 'CAD'), ownership_percent: '100', share: amount(n, 'CAD'), book_value: null, appreciation: null,
    notes: input.notes || null, holdings: [] });
  return 'ent-2';
};
`;

test('the accounts list shows the accounts and the core version', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts');
	await expect(page.getByRole('heading', { name: 'Accounts' })).toBeVisible();
	await expect(page.getByText('1 open account.')).toBeVisible();
	await expect(page.getByText('NeWT 9.9.9')).toBeVisible();
});

test('record one balance off cycle from the account screen', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts');
	await page.getByRole('link', { name: 'Example Chequing' }).click();
	await expect(page).toHaveURL(/\/accounts\/acc-1$/);
	await expect(page.getByRole('heading', { name: 'Example Chequing' })).toBeVisible();

	await page.getByRole('button', { name: 'Add entry' }).click();
	const form = page.getByRole('form', { name: 'New entry' });
	await form.getByRole('button', { name: 'Save entry' }).click();
	await expect(form.getByRole('alert')).toHaveText('enter an amount');

	await form.getByLabel('Balance (CAD)').fill('1,250.00');
	await form.getByLabel('Notes').fill('Payday');
	await form.getByRole('button', { name: 'Save entry' }).click();
	await expect(form).toBeHidden();

	const newest = page.getByRole('row').nth(1);
	await expect(newest).toContainText('2026-12-20');
	await expect(newest).toContainText('1,250.00 CAD');
	await expect(newest).toContainText('Payday');

	await page.getByRole('link', { name: 'Accounts' }).first().click();
	await expect(page.getByText('Net worth 1,250.00 CAD')).toBeVisible();
});
