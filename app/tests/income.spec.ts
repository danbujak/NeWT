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
		charts: { summary_year: null, years: [] },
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

	const add = page.getByRole('button', { name: 'Add', exact: true });
	const main = await add.boundingBox();

	await page.getByRole('button', { name: 'Edit', exact: true }).click();
	await expect(page.getByRole('button', { name: 'Done' })).toBeVisible();
	expect(await places(page, 'View')).toEqual(years);
	await page.getByRole('button', { name: 'Cancel' }).click();

	await page.getByRole('button', { name: 'Sankey' }).click();
	await expect(page.getByRole('combobox', { name: 'Shown year' })).toBeVisible();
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
