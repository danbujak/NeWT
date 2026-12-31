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
  missing_rates: [], asset_class: 'Equities', holdings_classed: false, beneficiaries: [], entries: state.entries.map(rowFor) });
handlers.account_chart = () => ({ currency: 'CAD', owed: false, has_book_value: false, points: [] });
handlers.form_choices = () => ({ types: [], tax_treatments: [], groups: [], currencies: ['CAD', 'USD'], part_kinds: ['cash', 'invested', 'other'], classes: [] });
handlers.entry_form_from_update = () => {
  const last = state.entries[0];
  if (!last) return handlers.entry_form({});
  const form = handlers.entry_form({ entryId: last.id });
  return { ...form, input: { ...form.input, id: '', date: '2026-12-21' } };
};
handlers.entry_form = ({ entryId }) => {
  const old = state.entries.find((e) => e.id === entryId);
  const base = { account_name: 'Example Brokerage', account_currency: 'CAD', can_use_holdings: true, default_balances: [{ kind: 'cash', currency: 'CAD', amount: '' }],
    security_choices: securities.map(({ id, label, currency, kind }) => ({ id, label, currency, kind })) };
  const input = old ? { id: old.id, account_id: 'acc-1', date: old.date, ownership: '100', notes: '', balances: old.holdings.length ? [] : old.balances.map((p) => ({ kind: p.kind, currency: p.amount.currency, amount: p.amount.amount })), holdings: old.holdings }
    : { id: '', account_id: 'acc-1', date: '2026-12-20', ownership: '100', notes: '', balances: [{ kind: 'cash', currency: 'CAD', amount: '' }], holdings: [] };
  // A new entry on a holdings account says so, with empty values.
  const last = state.entries[0];
  if (!entryId && last && last.holdings.length) return { ...base, mode: 'holdings',
    input: { ...input, balances: [], holdings: last.holdings.map((h) => ({ ...h, value: '' })) } };
  return { ...base, input, tracks_holdings: !!(old && old.holdings.length), mode: old && old.holdings.length ? 'holdings' : 'balance' };
};
handlers.holdings_preview = ({ holdings }) => {
  const done = holdings.filter((h) => h.security_id && h.value.trim());
  const sum = (id) => done.filter((h) => h.security_id === id).reduce((n, h) => n + Number(h.value.replace(/,/g, '')), 0);
  const bits = [];
  if (sum('s-exa')) bits.push('Invested ' + sum('s-exa').toLocaleString('en-US', { minimumFractionDigits: 2 }) + ' USD');
  if (sum('s-cad')) bits.push('Cash ' + sum('s-cad').toLocaleString('en-US', { minimumFractionDigits: 2 }) + ' CAD');
  return { balances: [], summary: bits.length ? 'Balance: ' + bits.join(', ') : '', note: '' };
};
handlers.statement_check = ({ holdings, statementTotal }) => {
  const sum = holdings.reduce((n, h) => n + Number((h.value || '0').replace(/,/g, '')), 0);
  const total = sum ? amount(sum.toFixed(2), 'CAD') : null;
  const typed = Number(statementTotal.replace(/,/g, ''));
  const state = !statementTotal ? 'none' : Math.abs(typed - sum) < 0.01 ? 'matches' : 'short';
  const message = { none: '', matches: 'Matches the statement', short: 'Holdings are short of the statement' }[state];
  return { state, message, difference: null, total, totals_by_currency: [] };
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
	await expect(page.getByText('Asset class: Equities', { exact: false })).toBeVisible();

	await page.getByRole('button', { name: 'Add entry' }).click();
	const form = page.getByRole('form', { name: 'New entry' });
	await form.getByRole('button', { name: 'Use holdings instead' }).click();
	await page.getByRole('button', { name: 'Manual input' }).click();
	await form.getByLabel('Security 1').selectOption({ label: 'EXA · Example US Equity ETF (USD)' });
	await form.getByLabel('Value 1').fill('14,000');
	// In a wide window a lone holding still sits under its headings.
	const size = page.viewportSize()!;
	await page.setViewportSize({ width: 1600, height: 800 });
	const heading = await form.locator('.titles').boundingBox();
	const value = await form.getByLabel('Value 1').boundingBox();
	const security = await form.getByLabel('Security 1').boundingBox();
	expect(security!.x).toBeCloseTo(heading!.x, 0);
	expect(value!.y).toBeGreaterThan(heading!.y + heading!.height - 1);
	await page.setViewportSize(size);
	await form.getByRole('button', { name: '+ Add holding' }).click();
	await form.getByLabel('Security 2').selectOption({ label: 'CAD cash' });
	await form.getByLabel('Value 2').fill('1000');
	// Each holding has its own line, however wide the window.
	await page.setViewportSize({ width: 1600, height: 800 });
	const first = await form.getByLabel('Security 1').boundingBox();
	const second = await form.getByLabel('Security 2').boundingBox();
	expect(second!.x).toBeCloseTo(first!.x, 0);
	expect(second!.y).toBeGreaterThan(first!.y + first!.height - 1);
	await page.setViewportSize(size);
	await expect(form.getByTestId('holdings-total')).toHaveText('15000.00 CAD');
	await expect(form.getByTestId('statement-check')).toHaveText('No statement total entered yet');
	await form.getByLabel('Statement total').fill('16,000');
	await expect(form.getByTestId('statement-check')).toHaveText('Holdings are short of the statement');
	await form.getByLabel('Statement total').fill('15,000');
	await expect(form.getByTestId('statement-check')).toHaveText('Matches the statement');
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

	await page.getByRole('button', { name: 'Add entry' }).click();
	await expect(page.getByRole('button', { name: 'JSON input' })).toBeVisible();
	await page.getByRole('button', { name: 'Manual input' }).click();
	const next = page.getByRole('form', { name: 'New entry' });
	await expect(next.getByLabel('Value 1')).toHaveValue('15,000');
	await next.getByRole('button', { name: 'Cancel', exact: true }).click();

	await page.getByRole('button', { name: 'Edit', exact: true }).click();
	const again = page.getByRole('form', { name: 'Edit entry' });
	await again.getByRole('button', { name: 'Stop tracking holdings for this entry' }).click();
	await again.getByRole('button', { name: 'Continue' }).click();
	await expect(again.getByLabel(/\((USD|CAD)\)$/).first()).toBeVisible();
	await again.getByRole('button', { name: 'Cancel', exact: true }).click();
	await expect(page.getByText('Holdings (')).toHaveCount(0);

});
