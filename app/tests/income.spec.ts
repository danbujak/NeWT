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
		charts: { summary: [], lines: [], growth: [] },
		note: null
	},
	fetch_income_rates: { saved: false, error: null },
	add_starter_categories: null,
	income_section_editor: {
		sections,
		section: { id: 'q1', name: '2030-Q1', from: '2030-01-01', to: '2030-03-31', counted: true },
		year: 2030,
		whole_year: false,
		counted_by: null,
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

	await page.getByRole('button', { name: 'Details', exact: true }).click();
	const picker = await places(page, 'Section');
	expect(await places(page, 'View')).toEqual(years);

	await page.getByRole('button', { name: 'Money flow' }).click();
	await expect(page.getByRole('button', { name: 'Edit 2030-Q1 amounts' })).toBeVisible();
	expect(await places(page, 'View')).toEqual(years);
	expect(await places(page, 'Section')).toEqual(picker);

	// The figures switch stays put when clicked.
	const figures = await places(page, 'Figures on the diagrams');
	await page.getByRole('button', { name: 'Percent' }).click();
	expect(await places(page, 'Figures on the diagrams')).toEqual(figures);
	expect(await places(page, 'View')).toEqual(years);
	await page.getByRole('button', { name: 'Hidden' }).click();
	expect(await places(page, 'Figures on the diagrams')).toEqual(figures);

	await page.getByRole('button', { name: 'Years', exact: true }).click();
	await expect(page.getByRole('button', { name: 'Add a past year' })).toBeVisible();
	expect(await places(page, 'View')).toEqual(years);
}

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
