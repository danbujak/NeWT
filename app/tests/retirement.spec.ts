import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Retirement (spec 031), against the built UI with faked
// commands and made-up data.
const level = (name: string, income: string, rank: number) => ({
	id: name,
	name,
	income: '$' + income,
	monthly: null,
	form: { id: name, name, income, monthly: '' },
	status: 'Not Started',
	rank,
	progress: []
});

const core = `
const level = ${level.toString()};
state.levels = [level('Basics', '4,800', 4)];
handlers.retirement_screen = () => ({
  currency: 'CAD', missing_rate: null, current: null, levels: state.levels, steps: [], marks: [], desired_income: '',
  milestones: [], milestone_note: '', net_worth: '$1,000', sources: [], unplaced: null, classes: [], moved: [], accounts: [],
  incomes: [], income_total: null, ages: [], age: null, birth_year: '', inflation: '2'
});
handlers.save_retirement_level = ({ input }) => {
  state.levels = [...state.levels, level(input.name, input.income, 4)];
  return null;
};
`;

test('add a level on Retirement', async ({ page }) => {
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Retirement' }).click();
	await expect(page).toHaveURL(/\/retirement$/);
	await expect(page.getByText('$4,800')).toBeVisible();

	await page.getByRole('button', { name: 'Add level' }).click();
	await page.getByLabel('Name').fill('Plenty');
	await page.getByLabel('Income a year').fill('48000');
	await page.getByRole('button', { name: 'Save' }).click();
	await expect(page.getByRole('listitem', { name: 'Plenty' })).toBeVisible();
	expect(errors).toEqual([]);
});
