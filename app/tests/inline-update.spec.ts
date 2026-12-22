import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow tests for the Update button on the Accounts list (spec 026), against
// the built UI with faked commands. The fake core keeps one balance and
// whether it was updated today, so a save shows on the list.
const core = `
const amount = (text) => ({ amount: text.replace(/,/g, ''), currency: 'CAD', text });
state.balance = '1,000.00';
state.today = false;
state.stale = true;
handlers.accounts_overview = () => ({ as_of: '2026-12-20', display_currency: 'CAD', open_count: 1,
  net_worth: amount(state.balance), missing_rates: [],
  sections: [{ title: 'Cash', type_name: 'Cash', total: amount(state.balance), subsections: [{ title: 'Example Bank', total: null,
    accounts: [{ id: 'acc-1', name: 'Example Chequing', number_hint: null, type_name: 'Cash', category: 'asset',
      institution: 'Example Bank', tax_treatment: null, group: null, currency: 'CAD', ownership_percent: '100',
      closed_on: null, has_entries: true, first_entry_on: null, balance: amount(state.balance), share: amount(state.balance),
      updated_on: state.today ? '2026-12-20' : '2026-12-01', updated_today: state.today, inline_editable: true,
      edit_amount: state.balance.replace(/,/g, '') }] }] }] });
handlers.save_inline_balance = ({ accountId, amount: typed }) => {
  if (!/^[0-9.,]+$/.test(typed)) throw { field: 'amount', message: '"' + typed + '" is not a number' };
  if (typed.replace(/,/g, '') === state.balance.replace(/,/g, '') && !state.stale) return { saved: false, undo: null };
  state.previous = state.balance; state.balance = typed; state.today = true; state.stale = false;
  return { saved: true, undo: { entry_id: 'e1', previous: null } };
};
handlers.undo_inline_balance = () => { state.balance = state.previous; state.today = false; state.stale = true; return null; };
handlers.snapshot_check = () => ({ date: '2026-12-20', today: '2026-12-20', stale: [], updated: 1, total: 1, net_worth: amount(state.balance),
  missing_rates: [], last_snapshot: null, change: null, snapshot_on_date: false, message: '', unchanged_count: 0 });
handlers.account_detail = () => ({ id: 'acc-1', name: 'Example Chequing', institution: 'Example Bank', type_name: 'Cash',
  category: 'asset', tax_treatment: null, group: null, currency: 'CAD', default_ownership_percent: '100', credit_limit: null,
  number_hint: null, opened_on: null, closed_on: null, notes: null, display_currency: 'CAD', today: '2026-12-20',
  missing_rates: [], classification_note: 'Counts in Cash.', entries: [] });
handlers.account_chart = () => ({ currency: 'CAD', owed: false, has_book_value: false, points: [] });
handlers.form_choices = () => ({ types: [], tax_treatments: [], groups: [], currencies: ['CAD'], part_kinds: ['cash'], classes: [] });
handlers.entry_form = () => ({ input: { id: '', account_id: 'acc-1', date: '2026-12-20', ownership: '100', book_value: '',
  notes: '', parts: [{ kind: 'cash', currency: 'CAD', amount: '' }], holdings: [] }, book_value_allowed: true,
  account_name: 'Example Chequing', account_currency: 'CAD', mode: 'parts', can_use_holdings: false, security_choices: [], default_parts: [] });
handlers.entry_form_from_update = ({ amount: typed }) => ({ input: { id: '', account_id: 'acc-1', date: '2026-12-20', ownership: '100',
  book_value: '', notes: '', parts: [{ kind: 'cash', currency: 'CAD', amount: typed ?? '1000' }], holdings: [] }, book_value_allowed: true,
  account_name: 'Example Chequing', account_currency: 'CAD', mode: 'parts', can_use_holdings: false, security_choices: [], default_parts: [] });
`;

test('update a balance, see Updated turn green, undo, cancel, and open the entry form', async ({
	page
}) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts');
	const row = page.getByRole('row', { name: /Example Chequing/ });

	await row.getByRole('button', { name: 'Update Example Chequing' }).click();
	await page.getByRole('textbox', { name: 'New balance for Example Chequing' }).fill('1,250.00');
	await page.keyboard.press('Enter');
	await expect(row).toContainText('1,250.00 CAD');
	await expect(row.getByText('2026-12-20 today')).toBeVisible();

	await row.getByRole('button', { name: 'Undo the update of Example Chequing' }).click();
	await expect(row).toContainText('1,000.00 CAD');
	await expect(row.getByText('today')).toBeHidden();

	await row.getByRole('button', { name: 'Update Example Chequing' }).click();
	await page.getByRole('textbox').fill('999');
	await row.getByRole('button', { name: /^Cancel the update/ }).click();
	await expect(row).toContainText('1,000.00 CAD');

	await row.getByRole('button', { name: 'Update Example Chequing' }).click();
	await page.getByRole('textbox').fill('abc');
	await row.getByRole('button', { name: /^Accept and record/ }).click();
	await expect(page.getByRole('alert')).toHaveText('"abc" is not a number');
	await row.getByRole('button', { name: /^Open the entry form/ }).click();
	await expect(page).toHaveURL(/\/accounts\/acc-1\?entry=new/);
	await expect(page.getByRole('form', { name: 'New entry' })).toBeVisible();
	// The form starts from the last values, with the typed amount carried in.
	await expect(page.getByLabel('Amount')).toHaveValue('abc');
});

test('Record snapshot opens from the Accounts list', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts');
	await page.getByRole('button', { name: /Record snapshot/ }).click();
	await expect(page.getByRole('group', { name: 'Record snapshot' })).toBeVisible();
});
