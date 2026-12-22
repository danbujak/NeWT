import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for spec 020: from an account screen, paste a statement's JSON
// into a new entry, choose a class for the new security, fill, see the live
// balance and save. The fake core stands in for the Rust reading; all data is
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
  missing_rates: [], asset_class: 'Equities', holdings_classed: false, entries: state.entries.map(rowFor) });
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
handlers.entry_form_from_update = () => handlers.entry_form({});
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
handlers.statement_check = () => ({ state: 'none', message: '', difference: null,
  total: amount('15000.00', 'CAD'), totals_by_currency: [] });
handlers.holdings_paste_prompt = () => 'THE PROMPT';
handlers.read_pasted_holdings = ({ text }) => {
  if (!text.includes('newt_holdings')) return { lines: [], as_of: null, as_of_note: '', statement_total: null, statement_total_note: '', removed: [],
    problems: ['No JSON was found in the paste. Ask the LLM to return only the JSON.'], class_choices: [], can_fill: false };
  return { lines: [
    { position: 1, status: 'matched', security_id: 's-exa', label: 'EXA · Example US Equity ETF (USD)', candidates: [], kind: 'invested', symbol: 'EXA', exchange: '', name: 'x', currency: 'USD',
      value: amount('14,000.00', 'USD'), units: null, class_id: 'c1', class_label: 'Equities / US equity', message: '', combined: 1 },
    { position: 2, status: 'new', security_id: null, label: 'EXMM · Example Money Market Fund (CAD)', candidates: [], kind: 'cash_like', symbol: 'EXMM', exchange: '', name: 'Example Money Market Fund', currency: 'CAD',
      value: amount('1,000.00', 'CAD'), units: null, class_id: null, class_label: '', message: '', combined: 1 } ],
    as_of: null, as_of_note: '', statement_total: null, statement_total_note: '', removed: [], problems: [],
    class_choices: [{ value: 'c1', label: 'Equities / US equity' }, { value: 'c2', label: 'Cash' }], can_fill: true };
};
handlers.apply_pasted_holdings = () => {
  securities.push({ id: 's-mm', label: 'EXMM · Example Money Market Fund (CAD)', currency: 'CAD', kind: 'cash_like', name: 'Example Money Market Fund', symbol: 'EXMM' });
  return { holdings: [{ security_id: 's-exa', value: '14000', quantity: '' }, { security_id: 's-mm', value: '1000', quantity: '' }],
    security_choices: securities.map(({ id, label, currency, kind }) => ({ id, label, currency, kind })), statement_total: null };
};
`;

test('paste holdings into a new entry, pick a class, fill and save', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts/acc-1');
	await page.getByRole('button', { name: 'Add entry' }).click();
	const form = page.getByRole('form', { name: 'New entry' });
	await form.getByRole('button', { name: 'Use holdings instead' }).click();
	await page.getByRole('button', { name: 'JSON input' }).click();

	const paste = page.getByRole('group', { name: 'Paste holdings' });
	await paste.getByLabel('Pasted holdings').fill('not json');
	await paste.getByRole('button', { name: 'Read it' }).click();
	await expect(paste.getByRole('alert')).toContainText('No JSON was found');

	await paste.getByLabel('Pasted holdings').fill('{"newt_holdings": 1}');
	await paste.getByRole('button', { name: 'Read it' }).click();
	const fill = paste.getByRole('button', { name: 'Fill the holdings' });
	await expect(fill).toBeDisabled();
	await paste.getByLabel('Class for line 2').selectOption({ label: 'Cash' });
	await fill.click();

	await expect(form.getByLabel('Value 1')).toHaveValue('14000');
	await expect(form.getByLabel('Security 2')).toHaveValue('s-mm');
	await expect(form.getByTestId('holdings-total')).toHaveText('15000.00 CAD');
	await form.getByRole('button', { name: 'Save entry' }).click();
	await expect(form).toBeHidden();
	await expect(page.getByRole('row').nth(1)).toContainText('Holdings (2)');
});
