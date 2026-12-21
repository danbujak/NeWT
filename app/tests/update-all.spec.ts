import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Update all and Record snapshot (spec 010), against the built
// UI with faked commands. The fake core keeps which entries are saved and
// which snapshots are recorded in the page's localStorage, so the test can
// check what was sent. All data is made up.
const core = `
const amount = (text, c) => ({ amount: text.replace(/,/g, ''), currency: c, text });
const load = () => JSON.parse(localStorage.getItem('core') || '{"entries":{},"snapshots":[]}');
const store = (s) => localStorage.setItem('core', JSON.stringify(s));
const accounts = [
  { id: 'acc-1', name: 'Example Chequing', type: 'Cash', currency: 'CAD', amount: '1000' },
  { id: 'acc-2', name: 'Example Brokerage', type: 'Investment', currency: 'USD', amount: '900' },
  { id: 'acc-3', name: 'Example Car', type: 'Vehicle', currency: 'CAD', amount: '0' }
];
const stale = (s, id) => !(id in s.entries);
const row = (a, s) => ({ id: a.id, name: a.name, number_hint: null, institution: 'Example Bank', tax_treatment: null, type_name: a.type,
  category: 'asset', currency: a.currency, last_balance: amount('1,000.00', a.currency), last_on: '2026-09-30',
  stale: stale(s, a.id), offer_unchanged: stale(s, a.id), show_ownership: false, show_book_value: false, holdings_mode: false, can_enter_holdings: false, holdings: [],
  start: { account_id: a.id, ownership: '100', book_value: '', holdings: [], statement_total: '', use_holdings: false,
    parts: [{ kind: a.type === 'Investment' ? 'invested' : 'cash', currency: a.currency, amount: s.entries[a.id] || a.amount, added: false }] } });
const summary = (s) => ({ net_worth: amount('2,000.00', 'CAD'), missing_rates: [], last_snapshot: '2026-09-30',
  change: amount('+100.00', 'CAD'), updated: Object.keys(s.entries).length, total: accounts.length,
  snapshot_on_date: s.snapshots.length > 0 });
handlers.update_all_screen = () => {
  const s = load();
  const sections = accounts.map((a) => ({ type_name: a.type, accounts: [row(a, s)] }));
  return { date: '2026-12-20', today: '2026-12-20', display_currency: 'CAD', sections, summary: summary(s) };
};
handlers.security_choices = () => [];
handlers.form_choices = () => ({ types: [], tax_treatments: [], groups: [], currencies: ['CAD', 'USD'], part_kinds: ['cash', 'invested', 'other'], classes: [] });
const view = (rate) => ({ rate, tag: rate.rate ? (rate.typed ? 'Typed by you' : 'Bank of Canada, ' + rate.rate_date) : null,
  needs_fetch: !rate.typed && !rate.rate, error: null });
handlers.rate_view = ({ rate }) => view(rate);
handlers.fetch_update_rate = ({ date }) => view({ rate: '1.375', typed: false, source: 'bank_of_canada', rate_date: '2026-12-18', for_date: date });
handlers.check_update_row = ({ row }) => {
  const a = accounts.find((x) => x.id === row.account_id);
  const now = row.parts[0].amount.replace(/,/g, '');
  const changed = now !== a.amount;
  return { changed, errors: [], blocked: false, holdings: [], total: { in_account_currency: null, by_currency: [], text: '' }, statement: { state: 'none', difference: null, message: '' }, parts: row.parts.map(() => ({ changed,
    difference: changed ? amount('+100.00', a.currency) : null })) };
};
handlers.save_update_row = ({ row }) => {
  const s = load();
  s.entries[row.account_id] = row.parts[0].amount;
  s.log = [...(s.log || []), 'save ' + row.account_id];
  store(s);
  const a = accounts.find((x) => x.id === row.account_id);
  return { row: row_(a, s), summary: summary(s), undo: { entry_id: 'ent-' + a.id, previous: null } };
};
const row_ = row;
handlers.save_unchanged_row = ({ accountId }) => {
  const s = load();
  const a = accounts.find((x) => x.id === accountId);
  s.entries[a.id] = a.amount;
  s.log = [...(s.log || []), 'unchanged ' + a.id];
  store(s);
  return { row: row(a, s), summary: summary(s), undo: { entry_id: 'ent-' + a.id, previous: null } };
};
handlers.undo_update_row = ({ undo }) => {
  const s = load();
  const id = undo.entry_id.replace('ent-', '');
  delete s.entries[id];
  s.log = [...(s.log || []), 'undo ' + id];
  store(s);
  return { row: row(accounts.find((x) => x.id === id), s), summary: summary(s) };
};
// Example Car has no balance yet, so it can't be marked unchanged.
const hasBalance = (a) => a.id !== 'acc-3';
const check = (date, skip, s) => ({ date, existing: s.snapshots.includes(date), net_worth: amount('2,100.00', 'CAD'), missing_rates: [],
  last_snapshot: '2026-09-30', change: amount('+200.00', 'CAD'),
  unchanged_count: accounts.filter((a) => stale(s, a.id) && hasBalance(a) && !skip.includes(a.id)).length,
  stale: accounts.filter((a) => stale(s, a.id)).map((a) => ({ id: a.id, name: a.name, number_hint: null, institution: 'Example Bank',
    last_on: hasBalance(a) ? '2026-09-30' : null, has_balance: hasBalance(a) })) });
handlers.snapshot_check = ({ date, skip }) => check(date, skip, load());
handlers.mark_unchanged = ({ date, skip }) => {
  const s = load();
  const marked = accounts.filter((a) => stale(s, a.id) && hasBalance(a) && !skip.includes(a.id));
  marked.forEach((a) => { s.entries[a.id] = a.amount; });
  s.log = [...(s.log || []), 'mark ' + marked.map((a) => a.id).join(',')];
  store(s);
  return { entry_ids: marked.map((a) => 'ent-' + a.id), account_ids: marked.map((a) => a.id), check: check(date, skip, s) };
};
handlers.undo_mark_unchanged = ({ date, entryIds, skip }) => {
  const s = load();
  entryIds.forEach((e) => { delete s.entries[e.replace('ent-', '')]; });
  s.log = [...(s.log || []), 'unmark ' + entryIds.join(',')];
  store(s);
  return check(date, skip, s);
};
handlers.record_snapshot = ({ date }) => {
  const s = load();
  s.snapshots.push(date);
  store(s);
  return { checkin_id: 'chk-1', date, created: true, net_worth: amount('2,100.00', 'CAD') };
};
handlers.undo_snapshot = () => { const s = load(); s.snapshots = []; store(s); return null; };
`;

test('save two rows, undo one, then record a snapshot with a stale account listed', async ({
	page
}) => {
	await fakeTauri(page, {}, core);
	await page.goto('/accounts');
	await page.getByRole('link', { name: 'Update all' }).last().click();
	await expect(page).toHaveURL(/\/update-all$/);
	await expect(page.getByRole('heading', { name: 'Update all' })).toBeVisible();

	// The rate is fetched straight away and tagged.
	await expect(page.getByTestId('fx-tag')).toHaveText('Bank of Canada, 2026-12-18');
	await expect(page.getByLabel('1 USD in CAD')).toHaveValue('1.375');
	await expect(page.getByTestId('progress')).toHaveText('0 of 3 accounts updated since 2026-09-30');

	const chequing = page.getByRole('group', { name: 'Example Chequing' });
	await chequing.getByLabel('Cash CAD').fill('1,100');
	await expect(chequing.getByText('+100.00 CAD')).toBeVisible();
	await chequing.getByRole('button', { name: 'Save' }).click();
	await expect(chequing).toContainText('Saved');
	await expect(chequing.getByLabel('Cash CAD')).toBeDisabled();

	const broker = page.getByRole('group', { name: 'Example Brokerage' });
	await broker.getByLabel('Invested USD').fill('950');
	await broker.getByRole('button', { name: 'Save' }).click();
	await expect(broker).toContainText('Saved');
	await expect(page.getByTestId('progress')).toHaveText('2 of 3 accounts updated since 2026-09-30');

	await broker.getByRole('button', { name: 'Undo' }).click();
	await expect(broker).not.toContainText('Saved');
	await expect(broker.getByLabel('Invested USD')).toBeEnabled();
	await expect(page.getByTestId('progress')).toHaveText('1 of 3 accounts updated since 2026-09-30');

	// The brokerage's balance didn't change: mark it so.
	await broker.getByRole('button', { name: 'Balance unchanged' }).click();
	await expect(broker).toContainText('Saved');
	await expect(page.getByTestId('progress')).toHaveText('2 of 3 accounts updated since 2026-09-30');

	// Leave and come back: the saved row is still saved and not stale.
	await page.reload();
	await expect(page.getByTestId('progress')).toHaveText('2 of 3 accounts updated since 2026-09-30');
	await expect(page.getByRole('group', { name: 'Example Chequing' })).not.toContainText(
		'Not updated since'
	);

	await page.getByRole('button', { name: 'Record snapshot' }).click();
	const panel = page.getByRole('group', { name: 'Record snapshot' });
	await expect(panel).toContainText('Not updated since the last snapshot (2026-09-30)');
	await expect(panel).not.toContainText('Example Brokerage');
	await expect(panel).toContainText('Example Car');
	await panel.getByRole('button', { name: 'Record anyway' }).click();
	await expect(panel).toContainText('Snapshot recorded for 2026-12-20: 2,100.00 CAD');

	const sent = await page.evaluate(() => JSON.parse(localStorage.getItem('core')!));
	expect(sent.log).toEqual(['save acc-1', 'save acc-2', 'undo acc-2', 'unchanged acc-2']);
	expect(Object.keys(sent.entries)).toEqual(['acc-1', 'acc-2']);
	expect(sent.snapshots).toEqual(['2026-12-20']);
});

test('mark the rest unchanged leaves the typed row and the account with no balance, then record', async ({
	page
}) => {
	await fakeTauri(page, {}, core);
	await page.goto('/update-all');
	await expect(page.getByTestId('progress')).toHaveText('0 of 3 accounts updated since 2026-09-30');

	// Typed but not saved: Mark the rest unchanged must leave it alone.
	const chequing = page.getByRole('group', { name: 'Example Chequing' });
	await chequing.getByLabel('Cash CAD').fill('1,100');
	await expect(chequing.getByText('+100.00 CAD')).toBeVisible();

	await page.getByRole('button', { name: 'Record snapshot' }).click();
	const panel = page.getByRole('group', { name: 'Record snapshot' });
	await panel.getByRole('button', { name: 'Mark 1 unchanged' }).click();
	await expect(panel).toContainText('Marked 1 account unchanged.');
	await expect(panel).toContainText('Example Chequing');
	await expect(panel).toContainText('Example Car');
	await expect(panel).not.toContainText('Example Brokerage');
	await expect(page.getByTestId('progress')).toHaveText('1 of 3 accounts updated since 2026-09-30');
	await expect(chequing.getByLabel('Cash CAD')).toHaveValue('1,100');
	await expect(page.getByRole('group', { name: 'Example Brokerage' })).not.toContainText(
		'Not updated since'
	);

	// Undo puts it back.
	await panel.getByRole('button', { name: 'Undo' }).click();
	await expect(panel).toContainText('Example Brokerage');
	await expect(page.getByTestId('progress')).toHaveText('0 of 3 accounts updated since 2026-09-30');
	await panel.getByRole('button', { name: 'Mark 1 unchanged' }).click();
	await expect(panel).toContainText('Marked 1 account unchanged.');

	await panel.getByRole('button', { name: 'Record anyway' }).click();
	await expect(panel).toContainText('Snapshot recorded for 2026-12-20');
	await expect(panel).not.toContainText('Marked 1 account');

	const sent = await page.evaluate(() => JSON.parse(localStorage.getItem('core')!));
	expect(sent.log).toEqual(['mark acc-2', 'unmark ent-acc-2', 'mark acc-2']);
	expect(sent.snapshots).toEqual(['2026-12-20']);
});
