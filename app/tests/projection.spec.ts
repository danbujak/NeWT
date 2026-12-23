import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Projection (spec 030), against the built UI with faked
// commands, made-up data and the real ECharts.
const core = `
state.saved = { target: '', saving: '', growth: '6', plan_year: '', plan_amount: '', plan_saving: '', plan_growth: '', birth_year: '' };
const amount = (text) => ({ amount: text.replace(/,/g, ''), currency: 'CAD', text });
const at = (date, text) => ({ date, value: amount(text) });
handlers.projection_screen = ({ typed }) => {
  const input = typed || state.saved;
  return {
    display_currency: 'CAD', input, today_value: amount('1,000.00'), note: null,
    reach_saving: input.target ? '2040' : null, reach_coast: input.target ? '2050' : null,
    chart: {
      from: '2021-12-23', to: '2031-12-23',
      actual: [at('2025-12-31', '900.00'), at('2026-12-23', '1,000.00')],
      saving: [at('2026-12-23', '1,000.00'), at('2027-12-23', '1,200.00')],
      coast: [at('2026-12-23', '1,000.00'), at('2027-12-23', '1,060.00')],
      plan: [], goals: [], target: input.target ? amount(input.target) : null, top: '6000', target_above: false
    }
  };
};
handlers.save_projection = ({ input }) => { state.saved = input; return null; };
`;

test('type a target on Projection and see when it is reached', async ({ page }) => {
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Projection' }).click();
	await expect(page).toHaveURL(/\/projection$/);
	await expect(page.getByText('Type a target').first()).toBeVisible();

	await page.getByLabel('Target', { exact: true }).fill('5000');
	await expect(page.getByText('2040', { exact: true })).toBeVisible();
	await page.getByLabel('Target', { exact: true }).press('Enter');

	await expect(
		page.getByRole('img', { name: 'Net worth by year, actual and projected' }).locator('svg')
	).toBeVisible();

	await page.getByRole('link', { name: 'Goals' }).click();
	await page.getByRole('link', { name: 'Projection' }).click();
	await expect(page.getByLabel('Target', { exact: true })).toHaveValue('5000');
	expect(errors).toEqual([]);
});
