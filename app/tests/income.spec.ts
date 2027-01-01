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

test('the Income switches stay where they are on every view', async ({ page }) => {
	await fakeTauri(page, fakes);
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
});
