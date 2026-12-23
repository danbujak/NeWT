import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Goals (spec 029), against the built UI with faked commands and
// made-up data: add a bucket, then put an account in it.
const core = `
state.buckets = [];
state.of = '';
state.target = '';
const row = (kind, label, amount) => ({ kind, label, indented: false, amount, target: kind === 'bucket' ? state.target : '', gap: '', next_target: '', still_to_go: '', share: null, target_share: null });
const years = () => ({ this_year: 2026, next_year: 2027, has_targets: !!state.target, further: [], years: [
  { year: '2026', net_worth_target: '', rent_target: '', rent_actual: '', buckets: state.target ? [{ bucket_id: 'bkt-1', target: state.target }] : [] },
  { year: '2027', net_worth_target: '', rent_target: '', rent_actual: '', buckets: [] }
] });
handlers.save_goal_targets = ({ form }) => { state.target = form.buckets[0].target; return null; };
handlers.goals_screen = () => ({
  ...years(),
  currency: 'CAD', missing_rate: null, income: [], has_income_buckets: false, rates: { income: '6', withdrawal: '4' },
  rows: state.buckets.length ? [
    ...state.buckets.map((b) => row('bucket', b.name, state.of === b.id ? '500' : '0')),
    row('net_worth', 'Net worth', '500')
  ] : [],
  unsorted: state.of ? null : { count: 1, total: '500' },
  buckets: state.buckets.map((b, i) => ({ ...b, group: '', description: '', income: 'none', first: i === 0, last: i === state.buckets.length - 1 })),
  groups: [],
  items: [{ kind: 'account', id: 'acc-1', label: 'Savings', detail: 'Example Bank', accounts: 'Savings', amount: '500', bucket_id: state.of }]
});
handlers.save_bucket = ({ input }) => { state.buckets.push({ id: 'bkt-1', name: input.name }); return 'bkt-1'; };
handlers.set_item_bucket = ({ bucketId }) => { state.of = bucketId; return null; };
`;

test('add a bucket on Goals and put an account in it', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Goals' }).click();
	await expect(page).toHaveURL(/\/goals$/);
	await expect(page.getByRole('heading', { name: 'No buckets yet' })).toBeVisible();

	await page.getByRole('button', { name: 'Edit buckets' }).first().click();
	const form = page.getByRole('form', { name: 'Add a bucket' });
	await form.getByLabel('Name').fill('House fund');
	await form.getByRole('button', { name: 'Add bucket' }).click();
	await page.getByRole('button', { name: 'Done' }).click();

	await expect(page.getByRole('status')).toContainText('1 item is not in a bucket yet');
	await page.getByRole('combobox', { name: 'Bucket for Savings (Example Bank)' }).selectOption('bkt-1');
	await expect(page.getByRole('status')).toHaveCount(0);
	const table = page.getByRole('table', { name: 'Buckets this year and next' });
	await expect(table.getByRole('row', { name: 'House fund 500' })).toBeVisible();

	await page.getByRole('button', { name: 'Edit targets' }).click();
	await page.getByLabel('House fund', { exact: true }).fill('900');
	await page.getByRole('button', { name: 'Save 2026' }).click();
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
handlers.goals_screen = () => ({
  this_year: 2026, next_year: 2027, has_targets: false, further: [], years: [],
  currency: 'CAD', missing_rate: null, income: [], has_income_buckets: false, rates: { income: '6', withdrawal: '4' },
  rows: [],
  unsorted: state.of ? null : { count: 1, total: '500' },
  buckets: [bucket], groups: [], items: []
});
handlers.read_sort_answer = () => ({ error: null, problems: [], answers: [{ kind: 'account', id: 'acc-1', bucket_id: 'bkt-1', note: '' }] });
handlers.save_sorting = ({ choices }) => { state.of = choices[0].bucket_id; return 1; };
`;

test("sort holdings by pasting an answer", async ({ page }) => {
  await fakeTauri(page, {}, sorting);
  await page.goto("/goals");
  await page.getByRole("link", { name: "Sort holdings" }).click();
  await expect(page).toHaveURL(/\/goals\/sort$/);
  await page.getByLabel("Pasted answer").fill('[{"item": 1}]');
  await page.getByRole("button", { name: "Read answer" }).click();
  await expect(
    page.getByRole("combobox", { name: "Bucket for Savings (Example Bank)" }),
  ).toHaveValue("bkt-1");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page).toHaveURL(/\/goals$/);
  await expect(page.getByRole("status")).toHaveCount(0);
});
