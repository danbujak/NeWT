import { expect, test, type Page } from '@playwright/test';
import { defaultFakes, fakeTauri } from './fakes';

// All made up.
const sections = [
	{ value: 'q1', label: '2030-Q1' },
	{ value: 'y29', label: '2029' }
];

const fakes = {
	...defaultFakes,
	income_screen: {
		currency: 'CAD',
		columns: [],
		rows: [],
		entries: [
			{ id: 'q1', name: '2030-Q1', year: 2030 },
			{ id: 'y29', name: '2029', year: 2029 }
		],
		summary_entry: 'q1',
		charts: { summary_year: null, years: [] },
		note: null
	},
	fetch_income_rates: { saved: false, error: null },
	add_starter_categories: null,
	income_section_editor: {
		sections,
		section: { id: 'q1', name: '2030-Q1', from: '2030-01-01', to: '2030-03-31' },
		year: 2030,
		whole_year: false,
		typed: false,
		lines: [],
		previous: [],
		categories: [],
		types: [],
		totals: []
	},
	income_lines_screen: {
		sections,
		section: 'q1',
		name: '2030-Q1',
		currency: 'CAD',
		flow: null,
		rental: null,
		note: null
	}
};

/** Where each choice of a switch is. */
async function places(page: Page, name: string) {
	const buttons = page.getByRole('group', { name, exact: true }).getByRole('button');
	await expect(buttons.first()).toBeVisible();
	return Promise.all((await buttons.all()).map((b) => b.boundingBox()));
}

for (const width of [900, 1280]) {
	test(`the Income switches stay where they are on every view at ${width}`, async ({ page }) => {
		await page.setViewportSize({ width, height: 720 });
		await switchesStay(page);
	});
}

async function switchesStay(page: Page) {
	const diagram = {
		boxes: [
			{ id: 'income', name: 'Income', column: 1, tone: 'source', value: '1', text: '1', percent: '100%' }
		],
		bands: []
	};
	await fakeTauri(page, {
		...fakes,
		income_lines_screen: { ...fakes.income_lines_screen, flow: diagram }
	});
	await page.goto('/income');
	const years = await places(page, 'View');

	const add = page.getByRole('button', { name: 'Add', exact: true });
	const main = await add.boundingBox();

	await page.getByRole('button', { name: 'Edit', exact: true }).click();
	await expect(page.getByRole('button', { name: 'Done' })).toBeVisible();
	expect(await places(page, 'View')).toEqual(years);
	await page.getByRole('button', { name: 'Cancel' }).click();

	await page.getByRole('button', { name: 'Sankey' }).click();
	await expect(page.getByRole('combobox', { name: 'Income entry' })).toBeVisible();
	expect(await places(page, 'View')).toEqual(years);
	expect(await add.boundingBox()).toEqual(main);

	// The figures switch stays put when clicked.
	const figures = await places(page, 'Figures on the diagrams');
	await page.getByRole('button', { name: 'Percent' }).click();
	expect(await places(page, 'Figures on the diagrams')).toEqual(figures);
	expect(await places(page, 'View')).toEqual(years);
	await page.getByRole('button', { name: 'Hidden' }).click();
	expect(await places(page, 'Figures on the diagrams')).toEqual(figures);

	await page.getByRole('button', { name: 'Years', exact: true }).click();
	await expect(add).toBeVisible();
	expect(await places(page, 'View')).toEqual(years);
}

test('Add asks for the entry in a pop-up', async ({ page }) => {
	await fakeTauri(page, fakes);
	await page.goto('/income');
	await page.getByRole('button', { name: 'Add', exact: true }).click();
	const dialog = page.getByRole('dialog', { name: 'Add income' });
	await expect(dialog.getByLabel('Start with the rows of')).toHaveValue('q1');
	await dialog.getByRole('button', { name: 'Cancel' }).click();
	await expect(dialog).toBeHidden();
});

test('a click on an income chart opens it large on Charts', async ({ page }) => {
	const money = (amount: string) => ({ amount, text: amount, currency: 'CAD' });
	const years = [2029, 2030].map((year) => ({
		year,
		so_far: false,
		gross: money('100000'),
		savings_growth: money('30000'),
		investment_growth: money('10000'),
		savings_share: '75%',
		investment_share: '25%'
	}));
	await fakeTauri(page, {
		...fakes,
		income_screen: {
			...fakes.income_screen,
			columns: [{ year: 2030, form: { year: '2030', usd_rate: '', figures: {} } }],
			charts: { summary_year: 2030, years }
		},
		dashboard_currency: 'CAD',
		charts_screen: { has_entries: false, chart: null, hover_values: true, notes: [] },
		projection_screen: {
			input: { target: '', saving: '', growth: '', birth_year: '' },
			display_currency: 'CAD',
			today_value: null,
			chart: null
		}
	});
	await page.goto('/income');
	await page.getByRole('link', { name: 'Where net worth growth came from' }).click();
	await expect(page).toHaveURL(/\/charts\?chart=income-growth/);
	const card = page.getByRole('region', { name: 'Where net worth growth came from' });
	await expect(card).toBeInViewport();
	await expect(card.getByRole('img').getByText('75%').first()).toBeVisible();
});
