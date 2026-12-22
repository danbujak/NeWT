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
