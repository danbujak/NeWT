import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Income from './Income.svelte';
import type { IncomeScreen } from './bindings.ts';
import { fakeCore } from './testing.ts';

afterEach(() => clearMocks());

const cell = (text: string) => ({ text, negative: false, muted: false });
const form = { year: '2030', usd_rate: '', figures: { salary: '100000' } };

const entry = (id: string, name: string) => ({
	id,
	name,
	year: Number(name.slice(0, 4)),
	gross: null,
	take_home: null,
	savings_growth: null,
	investment_growth: null
});

const none = {
	sections: [],
	section: null,
	year: 2030,
	whole_year: true,
	typed: false,
	lines: [],
	previous: [],
	categories: [],
	types: [],
	totals: []
};

const shown: IncomeScreen = {
	currency: 'CAD',
	columns: [{ year: 2030, so_far: false, typed: true, form }],
	rows: [
		{ kind: 'heading', label: 'Gross income', field: null, cells: [] },
		{
			kind: 'plain',
			label: 'Salary',
			field: 'salary',
			cells: [cell('100,000')]
		},
		{ kind: 'plain', label: 'Growth', field: null, cells: [cell('5,000')] }
	],
	charts: { summary_year: null, years: [] },
	entries: [entry('y:2030', '2030')],
	summary_entry: null,
	note: null
};

test('edits the typed figures and adds a past year', async () => {
	const calls = fakeCore({
		income_screen: shown,
		income_section_editor: none,
		save_income_years: null
	});
	render(Income);
	expect(await screen.findByText('100,000')).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
	await screen.findByRole('option', { name: 'Typed totals' });
	await fireEvent.change(screen.getByRole('combobox', { name: 'Income entry' }), { target: { value: 'typed' } });
	await fireEvent.input(screen.getByLabelText('Gross income Salary 2030'), {
		target: { value: '120000' }
	});
	expect(screen.queryByLabelText('Gross income Growth 2030')).toBeNull();

	await fireEvent.click(screen.getByRole('button', { name: '+ Add a past year' }));
	await fireEvent.input(screen.getByLabelText('Year'), {
		target: { value: '2030' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add year' }));
	expect(screen.getByText('2030 is already there')).toBeInTheDocument();
	await fireEvent.input(screen.getByLabelText('Year'), {
		target: { value: '2029' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add year' }));
	await fireEvent.input(screen.getByLabelText('Gross income Salary 2029'), {
		target: { value: '90000' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Done' }));

	const saved = await vi.waitFor(() => {
		const call = calls.find((c) => c.cmd === 'save_income_years');
		expect(call).toBeDefined();
		return call!;
	});
	expect(saved.args.shown).toEqual([form]);
	expect(saved.args.years).toEqual([
		{ year: '2029', usd_rate: '', figures: { salary: '90000' } },
		{ year: '2030', usd_rate: '', figures: { salary: '120000' } }
	]);
});

test('asks before deleting a year, and says when there is nothing', async () => {
	const calls = fakeCore({
		income_screen: shown,
		income_section_editor: none,
		delete_income_figures: null
	});
	render(Income);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
	await screen.findByRole('option', { name: 'Typed totals' });
	await fireEvent.change(screen.getByRole('combobox', { name: 'Income entry' }), { target: { value: 'typed' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Delete typed figures for 2030' }));
	expect(calls.some((c) => c.cmd === 'delete_income_figures')).toBe(false);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() =>
		expect(calls.find((c) => c.cmd === 'delete_income_figures')?.args).toEqual({
			year: 2030
		})
	);
	clearMocks();

	fakeCore({ income_screen: { ...shown, columns: [], rows: [] } });
	render(Income);
	expect(await screen.findByText('No income yet.')).toBeInTheDocument();
});

test('adds an entry from a pop-up, starting from the latest, and opens it', async () => {
	// jsdom has no modal dialogs.
	HTMLDialogElement.prototype.showModal = function () {
		this.open = true;
	};
	const calls = fakeCore({
		income_screen: shown,
		income_section_editor: { ...none, sections: [{ value: 'sec-2029', label: '2029' }] },
		new_income_section: 'sec-q1'
	});
	render(Income);

	await fireEvent.click(await screen.findByRole('button', { name: 'Add' }));
	await vi.waitFor(() => expect(screen.getByLabelText('Start with the rows of')).toHaveValue('sec-2029'));
	await fireEvent.input(screen.getByLabelText('Name'), { target: { value: '2030-Q1' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Create' }));

	await vi.waitFor(() =>
		expect(calls.find((c) => c.cmd === 'new_income_section')?.args).toMatchObject({
			section: { name: '2030-Q1' },
			copyFrom: 'sec-2029'
		})
	);
	expect(await screen.findByRole('button', { name: 'Done' })).toBeInTheDocument();
	expect(screen.queryByRole('dialog')).toBeNull();
});

test('picks the entry in the card, on both tabs and while editing', async () => {
	const calls = fakeCore({
		income_screen: {
			...shown,
			entries: [entry('sec-q1', '2030-Q1'), entry('sec-2029', '2029')]
		},
		income_lines_screen: () => ({
			currency: 'CAD',
			sections: [],
			section: 'sec-2029',
			name: '2029',
			flow: null,
			rental: null,
			note: null
		}),
		income_section_editor: none
	});
	render(Income);
	const pick = await screen.findByRole('combobox', { name: 'Income entry' });
	await fireEvent.change(pick, { target: { value: 'sec-2029' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Sankey' }));
	await vi.waitFor(() =>
		expect(calls.findLast((c) => c.cmd === 'income_lines_screen')?.args).toEqual({
			section: 'sec-2029'
		})
	);
	expect(screen.getByRole('region', { name: 'Summary' })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
	await vi.waitFor(() =>
		expect(calls.findLast((c) => c.cmd === 'income_section_editor')?.args).toEqual({
			section: 'sec-2029'
		})
	);
	expect(screen.getAllByRole('combobox', { name: 'Income entry' })).toHaveLength(1);
});

test('shows typed totals when a year with no section is picked while editing', async () => {
	fakeCore({
		income_screen: { ...shown, entries: [entry('sec-a', '2031'), entry('y:2030', '2030')] },
		income_section_editor: none
	});
	render(Income);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
	await fireEvent.change(screen.getByRole('combobox', { name: 'Income entry' }), {
		target: { value: 'y:2030' }
	});
	expect(await screen.findByLabelText('Gross income Salary 2030')).toBeInTheDocument();
});
