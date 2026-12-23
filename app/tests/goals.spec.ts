import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Goals (spec 029), against the built UI with faked commands and
// made-up data: add a bucket, then put an account in it.
const core = `
state.buckets = [];
state.of = '';
state.sets = [];
const cell = (target, amount) => ({ target, amount, gap: '' });
const set = () => state.sets[0];
const row = (kind, label, amount, id) => ({ kind, label, indented: false, bucket_id: id, share: null,
  cells: [...(set() ? [cell(kind === 'bucket' ? set().buckets[0].target : '', '')] : []), cell('', amount)] });
handlers.save_goals = ({ edit }) => { state.sets = edit.sets.map((s) => ({ ...s, was: s.date })); return null; };
handlers.series_screen = () => ({ display_currency: 'CAD', series: [], note: null });
handlers.goals_screen = () => ({
  currency: 'CAD', today: '2026-12-23', missing_rate: null, income: [], has_income_buckets: false, rates: { income: '6', withdrawal: '4' }, rent_now: '',
  sets: state.sets,
  columns: state.buckets.length ? [...state.sets.map((s) => ({ date: s.date, kind: 'future', source: '' })), { date: '2026-12-23', kind: 'today', source: '' }] : [],
  rows: state.buckets.length ? [
    ...state.buckets.map((b) => row('bucket', b.name, state.of === b.id ? '500' : '0', b.id)),
    row('net_worth', 'Net worth', '500', '')
  ] : [],
  unsorted: state.of ? null : { count: 1, total: '500' },
  buckets: state.buckets.map((b, i) => ({ ...b, group: '', description: '', income: 'none', first: i === 0, last: i === state.buckets.length - 1 })),
  groups: [],
  items: [{ kind: 'account', id: 'acc-1', label: 'Savings', detail: 'Example Bank', accounts: 'Savings', amount: '500', bucket_id: state.of }]
});
handlers.save_bucket = ({ input }) => { state.buckets.push({ id: 'bkt-1', name: input.name }); return 'bkt-1'; };
handlers.set_item_bucket = ({ bucketId }) => { state.of = bucketId; return null; };
`;

test('add a bucket on Targets and put an account in it', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Targets' }).click();
	await page.getByRole('button', { name: /Milestones/ }).click();
	await expect(page).toHaveURL(/\/targets$/);
	await expect(page.getByRole('heading', { name: 'No buckets yet' })).toBeVisible();

	await page.getByRole('button', { name: 'Edit buckets' }).first().click();
	const form = page.getByRole('form', { name: 'Add a bucket' });
	await form.getByLabel('Name').fill('House fund');
	await form.getByRole('button', { name: 'Add bucket' }).click();
	await page.getByRole('button', { name: 'Done' }).click();

	await expect(page.getByRole('status')).toContainText('1 item is not in a bucket yet');
	await page.getByRole('heading', { name: 'What is in each bucket' }).click();
	await page.getByRole('combobox', { name: 'Bucket for Savings (Example Bank)' }).selectOption('bkt-1');
	await expect(page.getByRole('status')).toHaveCount(0);
	const table = page.getByRole('table', { name: 'Milestones' });
	await expect(table.getByRole('row', { name: 'House fund 500' })).toBeVisible();

	await page.getByRole('button', { name: 'Add milestone' }).click();
	await page.getByLabel('Date', { exact: true }).fill('2028-06-30');
	await page.getByRole('button', { name: 'Add', exact: true }).click();
	await page.getByLabel('House fund target, 2028-06-30').fill('900');
	await page.getByRole('button', { name: 'Save', exact: true }).click();
	await expect(table.getByRole('row', { name: 'House fund 900 500' })).toBeVisible();
});

const sorting = `
state.buckets = [];
const bucket = { id: 'bkt-1', name: 'House fund', group: '', description: '', income: 'none', first: true, last: true };
handlers.sort_screen = () => ({
  missing_rate: null, buckets: [bucket], groups: [], rates: { income: '6', withdrawal: '4' },
  items: state.of ? [] : [{ number: 1, kind: 'account', id: 'acc-1', label: 'Savings', detail: 'Example Bank', accounts: 'Savings' }],
  prompt: state.of ? '' : 'Sort the items below.'
});
handlers.series_screen = () => ({ display_currency: 'CAD', series: [], note: null });
handlers.goals_screen = () => ({
  currency: 'CAD', today: '2026-12-23', columns: [], sets: [], rent_now: '', missing_rate: null, income: [], has_income_buckets: false, rates: { income: '6', withdrawal: '4' },
  rows: [],
  unsorted: state.of ? null : { count: 1, total: '500' },
  buckets: [bucket], groups: [], items: []
});
handlers.read_sort_answer = () => ({ error: null, problems: [], answers: [{ kind: 'account', id: 'acc-1', bucket_id: 'bkt-1', note: '' }] });
handlers.save_sorting = ({ choices }) => { state.of = choices[0].bucket_id; return 1; };
`;

test("sort holdings by pasting an answer", async ({ page }) => {
  await fakeTauri(page, {}, sorting);
  await page.goto("/targets?open=milestones");
  await page.getByRole("link", { name: "Sort holdings" }).click();
  await expect(page).toHaveURL(/\/targets\/sort$/);
  await page.getByLabel("Pasted answer").fill('[{"item": 1}]');
  await page.getByRole("button", { name: "Convert" }).click();
  await expect(
    page.getByRole("combobox", { name: "Bucket for Savings (Example Bank)" }),
  ).toHaveValue("bkt-1");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(/\/targets\?open=milestones$/);
  await expect(page.getByRole("status")).toHaveCount(0);
});
