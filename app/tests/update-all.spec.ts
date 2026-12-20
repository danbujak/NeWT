import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Update all (spec 010), against the built UI with faked
// commands. The fake core keeps the draft in the page's localStorage, the way
// the real core keeps it in local_settings, so it survives a reload. All data
// is made up.
const core = `
const amount = (text, c) => ({ amount: text.replace(/,/g, ''), currency: c, text });
const fresh = {
  version: 1, date: '2026-12-20', fx_rate: '', fx_typed: false, fx_source: '', fx_rate_date: '', fx_for: '',
  rows: [
    { account_id: 'acc-1', status: 'open', ownership: '100', book_value: '', parts: [{ kind: 'cash', currency: 'CAD', amount: '1000', added: false }] },
    { account_id: 'acc-2', status: 'open', ownership: '100', book_value: '', parts: [{ kind: 'invested', currency: 'USD', amount: '900', added: false }] },
    { account_id: 'acc-3', status: 'open', ownership: '100', book_value: '', parts: [{ kind: 'other', currency: 'CAD', amount: '0', added: false }] }
  ]
};
const stored = () => JSON.parse(localStorage.getItem('checkin_draft') || 'null');
const preview = (d) => {
  const n = (s) => d.rows.filter((r) => r.status === s).length;
  const confirmed = n('confirmed'), skipped = n('skipped'), left = d.rows.length - confirmed - skipped;
  const rate = d.fx_rate ? (d.fx_typed ? 'Typed by you' : 'Bank of Canada, ' + d.fx_rate_date) : null;
  return { rows: d.rows.map((r) => ({ status: r.status, parts: r.parts.map((p) => {
      const changed = r.account_id === 'acc-1' && p.amount.replace(/,/g, '') !== '1000';
      return { changed, difference: changed ? amount('+' + (Number(p.amount.replace(/,/g, '')) - 1000).toFixed(2), 'CAD') : null };
    }) })),
    errors: [], confirmed, skipped, left, net_worth: amount('2,000.00', 'CAD'), change: amount('+100.00', 'CAD'),
    last_checkin: '2026-09-30', missing_rates: [], fx_tag: rate, rate_needed: false,
    rate_needs_fetch: !d.fx_typed && !d.fx_rate, ready: left === 0 && confirmed > 0,
    to_do: left > 0 ? left + ' to confirm or skip' : null };
};
const account = (row, id, name, type, currency) => ({ row, id, name, institution: 'Example Bank', tax_treatment: null,
  type_name: type, category: 'asset', currency, last_balance: amount('1,000.00', currency), last_on: '2026-09-30',
  show_ownership: false, show_book_value: false });
handlers.checkin_screen = () => {
  const draft = stored() || fresh;
  return { display_currency: 'CAD', today: '2026-12-20', draft, preview: preview(draft), sections: [
    { type_name: 'Cash', accounts: [account(0, 'acc-1', 'Example Chequing', 'Cash', 'CAD')] },
    { type_name: 'Investment', accounts: [account(1, 'acc-2', 'Example Brokerage', 'Investment', 'USD')] },
    { type_name: 'Vehicle', accounts: [account(2, 'acc-3', 'Example Car', 'Vehicle', 'CAD')] } ] };
};
handlers.form_choices = () => ({ types: [], tax_treatments: [], groups: [], currencies: ['CAD', 'USD'], part_kinds: ['cash', 'invested', 'other'] });
handlers.update_checkin_draft = ({ draft }) => {
  localStorage.setItem('checkin_draft', JSON.stringify(draft));
  return { draft, preview: preview(draft) };
};
handlers.fetch_checkin_rate = ({ draft }) => {
  const d = { ...draft, fx_rate: '1.375', fx_typed: false, fx_source: 'bank_of_canada', fx_rate_date: '2026-12-18', fx_for: draft.date };
  localStorage.setItem('checkin_draft', JSON.stringify(d));
  return { draft: d, preview: preview(d) };
};
handlers.save_checkin = ({ draft }) => {
  localStorage.setItem('saved_checkin', JSON.stringify(draft));
  localStorage.removeItem('checkin_draft');
  const entries = draft.rows.filter((r) => r.status === 'confirmed').length;
  return { checkin_id: 'chk-1', date: draft.date, entries, skipped: draft.rows.length - entries };
};
`;

test('a full check-in: confirm some rows, skip one, reload, save', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts');
	await page.getByRole('link', { name: 'Update all' }).last().click();
	await expect(page).toHaveURL(/\/update-all$/);
	await expect(page.getByRole('heading', { name: 'Update all' })).toBeVisible();

	// The rate is fetched straight away and tagged.
	await expect(page.getByTestId('fx-tag')).toHaveText('Bank of Canada, 2026-12-18');
	await expect(page.getByLabel('1 USD in CAD')).toHaveValue('1.375');

	const chequing = page.getByRole('group', { name: 'Example Chequing' });
	await chequing.getByLabel('Cash CAD').fill('1,100');
	await expect(chequing.getByText('+100.00 CAD')).toBeVisible();
	await chequing.getByLabel('Confirm').check();
	await expect(chequing).toContainText('Confirmed');
	await expect(chequing.getByLabel('Cash CAD')).toBeDisabled();

	const car = page.getByRole('group', { name: 'Example Car' });
	await car.getByLabel('Skip').check();
	await expect(car).toContainText('Skipped');
	await expect(page.getByText('2 of 3 done')).toBeVisible();
	await expect(page.getByRole('button', { name: 'Save check-in' })).toBeDisabled();

	// Close and come back: the draft is as it was left.
	await page.reload();
	await expect(page.getByText('2 of 3 done')).toBeVisible();
	await expect(chequing.getByLabel('Cash CAD')).toHaveValue('1,100');
	await expect(chequing).toContainText('Confirmed');
	await expect(car).toContainText('Skipped');

	const broker = page.getByRole('group', { name: 'Example Brokerage' });
	await broker.getByLabel('Confirm').check();
	await expect(page.getByText('3 of 3 done')).toBeVisible();
	const save = page.getByRole('button', { name: 'Save check-in' });
	await expect(save).toBeEnabled();
	await save.click();

	await expect(page.getByRole('heading', { name: 'Check-in saved for 2026-12-20' })).toBeVisible();
	await expect(page.getByRole('status')).toContainText('2 entries, 1 account skipped.');
	const sent = await page.evaluate(() => JSON.parse(localStorage.getItem('saved_checkin')!));
	expect(sent.rows.map((r: { status: string }) => r.status)).toEqual([
		'confirmed',
		'confirmed',
		'skipped'
	]);
	expect(sent.rows[0].parts[0].amount).toBe('1,100');
	expect(sent.fx_rate).toBe('1.375');
});
