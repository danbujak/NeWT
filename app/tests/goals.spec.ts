import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Goals (spec 029), against the built UI with faked commands and
// made-up data: add a bucket, then put an account in it.
const core = `
state.buckets = [];
state.of = '';
handlers.goals_screen = () => ({
  currency: 'CAD', missing_rate: null,
  rows: state.buckets.length ? [
    ...state.buckets.map((b) => ({ kind: 'bucket', label: b.name, indented: false, amount: state.of === b.id ? '500' : '0', share: null })),
    { kind: 'net_worth', label: 'Net worth', indented: false, amount: '500', share: null }
  ] : [],
  unsorted: state.of ? null : { count: 1, total: '500' },
  buckets: state.buckets.map((b, i) => ({ ...b, group: '', description: '', first: i === 0, last: i === state.buckets.length - 1 })),
  groups: [],
  items: [{ kind: 'account', id: 'acc-1', label: 'Savings', detail: 'Example Bank', amount: '500', bucket_id: state.of }]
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
	const table = page.getByRole('table', { name: 'Buckets today' });
	await expect(table.getByRole('row', { name: 'House fund 500' })).toBeVisible();
});

const sorting = `
state.buckets = [];
const bucket = { id: 'bkt-1', name: 'House fund', group: '', description: '', first: true, last: true };
handlers.sort_screen = () => ({
  missing_rate: null, buckets: [bucket], groups: [],
  items: state.of ? [] : [{ number: 1, kind: 'account', id: 'acc-1', label: 'Savings', detail: 'Example Bank', accounts: 'Savings' }],
  prompt: state.of ? '' : 'Sort the items below.'
});
handlers.goals_screen = () => ({
  currency: 'CAD', missing_rate: null,
  rows: [{ kind: 'net_worth', label: 'Net worth', indented: false, amount: '500', share: null }],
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
