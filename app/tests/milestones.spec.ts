import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for net worth milestones (spec 037), against the built UI with
// faked commands and made-up data: add one, and see it in the table.
const core = `
state.saved = [];
const cell = (target) => ({ target, actual: '500', gap: '', gauge: null, estimated: false });
handlers.series_screen = () => ({ display_currency: 'CAD', series: [], note: null });
handlers.save_milestone = ({ edit }) => { state.saved.push(edit); return null; };
handlers.milestones_screen = () => ({
  currency: 'CAD', missing_rate: null, has_targets: true, earlier: null,
  columns: state.saved.map((s) => ({ date: s.date, target: '', change: '', kind: 'next', headline: '', progress: null, source: '', net_worth: s.net_worth, bucket_sum: '', notes: s.notes, has_typed_targets: false })),
  rows: state.saved.length ? [{ id: 'net_worth', kind: 'net_worth', label: 'Net worth', share: null, cells: state.saved.map((s) => cell(s.net_worth)) }] : []
});
`;

test('add a milestone on Targets', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Targets' }).click();
	await page.getByRole('button', { name: /Net worth milestones/ }).click();
	await page.getByRole('button', { name: 'Add milestone' }).click();
	await page.getByLabel('Date', { exact: true }).fill('2028-06-30');
	await page.getByRole('textbox', { name: 'Net worth' }).fill('900');
	await page.getByRole('button', { name: 'Save', exact: true }).click();
	const table = page.getByRole('table', { name: 'Net worth milestones' });
	await expect(table.getByRole('row', { name: /Net worth 900 500/ })).toBeVisible();
});
