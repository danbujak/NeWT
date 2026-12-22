import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for spec 019 part B: from an account screen, enter an entry as
// holdings, see it listed, edit it, and stop tracking holdings. The fake core
// keeps one made-up account in memory and echoes what was typed; all data is
// made up.
const core = `
const amount = (text, c) => ({ amount: text.replace(/,/g, ''), currency: c, text });
const securities = [
  { id: 's-exa', label: 'EXA · Example US Equity ETF (USD)', currency: 'USD', kind: 'invested', name: 'Example US Equity ETF', symbol: 'EXA' },
  { id: 's-cad', label: 'CAD cash', currency: 'CAD', kind: 'currency', name: 'CAD cash', symbol: '' }
];
state.entries = [];
const rowFor = (e) => ({ id: e.id, date: e.date, balances: e.balances, total: amount('0.00', 'CAD'), ownership_percent: '100',
  share: amount('0.00', 'CAD'), book_value: null, appreciation: null, notes: null,
  holdings: e.holdings.map((h) => { const s = securities.find((x) => x.id === h.security_id);
    return { security_id: s.id, symbol: s.symbol, name: s.name, class_label: 'Equities / US equity', kind_label: 'Investment',
      value: amount(h.value, s.currency), quantity: h.quantity || null }; }) });
handlers.account_detail = () => ({ id: 'acc-1', name: 'Example Brokerage', institution: 'Example Broker', type_name: 'Investment',
  category: 'asset', tax_treatment: null, group: null, currency: 'CAD', default_ownership_percent: '100', credit_limit: null,
  number_hint: null, opened_on: null, closed_on: null, notes: null, display_currency: 'CAD', today: '2026-12-20',
  missing_rates: [], classification_note: 'Counts in Equities.', entries: state.entries.map(rowFor) });
handlers.account_chart = () => ({ currency: 'CAD', owed: false, has_book_value: false, points: [] });
handlers.form_choices = () => ({ types: [], tax_treatments: [], groups: [], currencies: ['CAD', 'USD'], part_kinds: ['cash', 'invested', 'other'], classes: [] });
handlers.entry_form = ({ entryId }) => {
  const old = state.entries.find((e) => e.id === entryId);
  const base = { book_value_allowed: true, account_name: 'Example Brokerage', account_currency: 'CAD', can_use_holdings: true, default_balances: [{ kind: 'cash', currency: 'CAD', amount: '' }],
    security_choices: securities.map(({ id, label, currency, kind }) => ({ id, label, currency, kind })) };
  const input = old ? { id: old.id, account_id: 'acc-1', date: old.date, ownership: '100', book_value: '', notes: '', balances: old.holdings.length ? [] : old.balances.map((p) => ({ kind: p.kind, currency: p.amount.currency, amount: p.amount.amount })), holdings: old.holdings }
    : { id: '', account_id: 'acc-1', date: '2026-12-20', ownership: '100', book_value: '', notes: '', balances: [{ kind: 'cash', currency: 'CAD', amount: '' }], holdings: [] };
  return { ...base, input, mode: old && old.holdings.length ? 'holdings' : 'balance' };
};
handlers.holdings_preview = ({ holdings }) => {
  const done = holdings.filter((h) => h.security_id && h.value.trim());
  const sum = (id) => done.filter((h) => h.security_id === id).reduce((n, h) => n + Number(h.value.replace(/,/g, '')), 0);
  const bits = [];
  if (sum('s-exa')) bits.push('Invested ' + sum('s-exa').toLocaleString('en-US', { minimumFractionDigits: 2 }) + ' USD');
  if (sum('s-cad')) bits.push('Cash ' + sum('s-cad').toLocaleString('en-US', { minimumFractionDigits: 2 }) + ' CAD');
  return { balances: [], summary: bits.length ? 'Balance: ' + bits.join(', ') : '', note: '' };
};
handlers.save_entry = ({ input }) => {
  const id = input.id || 'ent-' + (state.entries.length + 1);
  const balances = input.holdings.map((h) => ({ kind: h.security_id === 's-exa' ? 'invested' : 'cash',
    amount: amount(h.value, h.security_id === 's-exa' ? 'USD' : 'CAD') }));
  const entry = { id, date: input.date, balances, holdings: input.holdings };
  state.entries = state.entries.filter((e) => e.id !== id);
  state.entries.unshift(entry);
  return id;
};
handlers.clear_entry_holdings = ({ id }) => { state.entries.find((e) => e.id === id).holdings = []; };
`;

test('enter holdings from the account screen, edit them, and stop tracking', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts/acc-1');
	await expect(page.getByRole('heading', { name: 'Example Brokerage' })).toBeVisible();
	await expect(page.getByText('Counts in Equities.')).toBeVisible();

	await page.getByRole('button', { name: 'Add entry' }).click();
	const form = page.getByRole('form', { name: 'New entry' });
	await form.getByRole('button', { name: 'Enter as holdings instead' }).click();
	await form.getByRole('button', { name: 'Use holdings' }).click();
	await form.getByLabel('Security 1').selectOption({ label: 'EXA · Example US Equity ETF (USD)' });
	await form.getByLabel('Value 1').fill('14,000');
	await form.getByRole('button', { name: '+ Add holding' }).click();
	await form.getByLabel('Security 2').selectOption({ label: 'CAD cash' });
	await form.getByLabel('Value 2').fill('1000');
	await expect(form.getByTestId('holdings-preview')).toHaveText(
		'Balance: Invested 14,000.00 USD, Cash 1,000.00 CAD'
	);
	await form.getByRole('button', { name: 'Save entry' }).click();
	await expect(form).toBeHidden();

	const newest = page.getByRole('row').nth(1);
	await expect(newest).toContainText('Holdings (2)');
	await expect(newest).toContainText('EXA · Example US Equity ETF');
	await expect(newest).toContainText('14,000 USD');

	await page.getByRole('button', { name: 'Edit', exact: true }).click();
	const edit = page.getByRole('form', { name: 'Edit entry' });
	await edit.getByLabel('Value 1').fill('15,000');
	await edit.getByRole('button', { name: 'Save entry' }).click();
	await expect(edit).toBeHidden();
	await expect(page.getByRole('row').nth(1)).toContainText('15,000 USD');

	await page.getByRole('button', { name: 'Edit', exact: true }).click();
	const again = page.getByRole('form', { name: 'Edit entry' });
	await again.getByRole('button', { name: 'Stop tracking holdings for this entry' }).click();
	await again.getByRole('button', { name: 'Continue' }).click();
	await expect(again.getByLabel('Amount').first()).toBeVisible();
	await again.getByRole('button', { name: 'Cancel', exact: true }).click();
	await expect(page.getByText('Holdings (')).toHaveCount(0);
});
