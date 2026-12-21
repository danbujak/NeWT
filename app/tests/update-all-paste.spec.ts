import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for spec 020 on Update all: paste a statement's JSON into one
// brokerage row, see the lines, the statement total and its check, and save.
// The fake core stands in for the Rust reading; all data is made up.
const core = `
const amount = (text, c) => ({ amount: text.replace(/,/g, ''), currency: c, text });
state.saved = null;
const choices = [
  { id: 's-exa', label: 'EXA · Example US Equity ETF (USD)', currency: 'USD', kind: 'invested' },
  { id: 's-usd', label: 'USD cash', currency: 'USD', kind: 'currency' }
];
const row = () => ({ id: 'acc-1', name: 'Example Brokerage', number_hint: null, institution: 'Example Broker', tax_treatment: null,
  type_name: 'Investment', category: 'asset', currency: 'USD', last_balance: amount('1,000.00', 'USD'), last_on: '2026-09-30',
  stale: !state.saved, offer_unchanged: false, show_ownership: false, show_book_value: false, holdings_mode: false, can_enter_holdings: true, holdings: [],
  start: { account_id: 'acc-1', ownership: '100', book_value: '', holdings: [], statement_total: '', use_holdings: false,
    parts: [{ kind: 'invested', currency: 'USD', amount: '1000', added: false }] } });
const summary = () => ({ net_worth: amount('1,000.00', 'CAD'), missing_rates: [], last_snapshot: null, change: null,
  updated: state.saved ? 1 : 0, total: 1, snapshot_on_date: false });
handlers.update_all_screen = () => ({ date: '2026-12-20', today: '2026-12-20', display_currency: 'CAD',
  sections: [{ type_name: 'Investment', accounts: [row()] }], summary: summary() });
handlers.security_choices = () => choices;
handlers.form_choices = () => ({ types: [], tax_treatments: [], groups: [], currencies: ['USD'], part_kinds: ['cash', 'invested', 'other'], classes: [] });
handlers.rate_view = ({ rate }) => ({ rate, tag: null, needs_fetch: false, error: null });
handlers.check_update_row = ({ row }) => {
  const sum = row.holdings.reduce((n, h) => n + Number(h.value || 0), 0);
  const total = Number(row.statement_total || 0);
  return { changed: true, errors: [], blocked: false, parts: [],
    holdings: row.holdings.map(() => ({ changed: true, difference: null })),
    total: { in_account_currency: amount(String(sum), 'USD'), by_currency: [], text: 'Total ' + sum + ' USD' },
    statement: total === sum ? { state: 'matches', difference: null, message: 'Matches the statement' } : { state: 'none', difference: null, message: '' } };
};
handlers.holdings_paste_prompt = () => 'THE PROMPT';
handlers.read_pasted_holdings = () => ({ lines: [
  { position: 1, status: 'matched', security_id: 's-exa', label: choices[0].label, candidates: [], kind: 'invested', symbol: 'EXA', exchange: '', name: 'x', currency: 'USD',
    value: amount('950.00', 'USD'), units: null, class_id: 'c1', class_label: 'Equities / US equity', message: '', combined: 1 },
  { position: 2, status: 'matched', security_id: 's-usd', label: 'USD cash', candidates: [], kind: 'cash', symbol: '', exchange: '', name: '', currency: 'USD',
    value: amount('50.00', 'USD'), units: null, class_id: 'c2', class_label: 'Cash', message: '', combined: 1 } ],
  as_of: null, as_of_note: '', statement_total: amount('1,000.00', 'USD'), statement_total_note: '', removed: [], problems: [], class_choices: [], can_fill: true });
handlers.apply_pasted_holdings = () => ({ holdings: [{ security_id: 's-exa', value: '950', quantity: '' }, { security_id: 's-usd', value: '50', quantity: '' }],
  security_choices: choices, statement_total: '1000' });
handlers.save_update_row = ({ row }) => { state.saved = row; return { row: row_(), summary: summary(), undo: { entry_id: 'e1', previous: null } }; };
const row_ = row;
`;

test('paste holdings into an Update all row, check the statement and save', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/update-all');
	const row = page.getByRole('group', { name: 'Example Brokerage' });
	await row.getByRole('button', { name: 'Paste holdings' }).click();
	await row.getByLabel('Pasted holdings').fill('{"newt_holdings": 1}');
	await row.getByRole('button', { name: 'Read it' }).click();
	await row.getByRole('button', { name: 'Fill the holdings' }).click();

	await expect(row.getByLabel('Value 1')).toHaveValue('950');
	await expect(row.getByLabel('Value 2')).toHaveValue('50');
	await expect(row.getByLabel(/Statement total USD/)).toHaveValue('1000');
	await expect(row.getByText('Matches the statement')).toBeVisible();
	await row.getByRole('button', { name: 'Save' }).click();
	await expect(row.getByRole('button', { name: 'Undo' })).toBeVisible();
});
