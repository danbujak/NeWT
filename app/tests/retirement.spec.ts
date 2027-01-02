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
  currency: 'CAD', missing_rate: null, current: null, levels: state.levels, steps: [],
  milestones: [], milestone_note: '', net_worth: '$1,000', sources: [], unplaced: null, classes: [], moved: [], accounts: [],
  incomes: [], income_total: null, birth_year: '', inflation: '2'
});
const plan = { id: '', name: 'Plan 1', retire_age: '', last_age: '95', must: '', nice: '0', saving: '',
  tax_rate: '0', cut_on: true, cut_by: '50', cut_below: '20', invested_as: 'today', lower_returns: '0' };
handlers.simulation_screen = () => ({
  currency: 'CAD', plans: [], plan: { ...plan, ...state.plan }, starts_from: '$900', left_out: [],
  invested: "today's mix", choices: [], classes: [], stamp: '', saved: [],
  missing: state.plan ? null : 'Add the age to retire at.'
});
handlers.save_retirement_plan = ({ input }) => {
  state.plan = { ...input, id: 'p1' };
  return 'p1';
};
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
	await page.getByRole('button', { name: 'Save', exact: true }).click();
	await expect(page.getByRole('listitem', { name: 'Plenty' })).toBeVisible();
	expect(errors).toEqual([]);
});

test('a plan can be run once it is typed', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/retirement');
	const run = page.getByRole('button', { name: 'Run' });
	await expect(run).toBeDisabled();
	await page.getByLabel('Retire at age').fill('60');
	await page.getByLabel('Retire at age').blur();
	await expect(run).toBeEnabled();
	await expect(page.getByLabel('Retire at age')).toHaveValue('60');
});
