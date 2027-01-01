import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import IncomeSectionEditor from './IncomeSectionEditor.svelte';
import type { IncomeCategoryRow, IncomeEditor, IncomeLineInput } from './bindings.ts';
import { fakeCore } from './testing.ts';

// All figures are made up.

afterEach(() => clearMocks());

const category = (id: string, name: string, kind: string): IncomeCategoryRow => ({
	form: { id, name, kind, counts_as: 'none', direction: kind === 'income' ? 'in' : 'out' },
	type_label: kind,
	counts_as_label: 'Nothing',
	first: true,
	last: true,
	has_lines: true
});

const line = (id: string, category_id: string, amount: string): IncomeLineInput => ({
	id,
	from: '2030-01-01',
	date: '2030-12-31',
	category_id,
	amount,
	currency: 'CAD',
	source: '',
	note: '',
	whole_year: true
});

const section = {
	id: 'sec-2030',
	name: '2030',
	from: '2030-01-01',
	to: '2030-12-31',
	counted: true
};

const editor: IncomeEditor = {
	sections: [
		{ value: 'sec-2030', label: '2030' },
		{ value: 'sec-2029', label: '2029' }
	],
	section,
	year: 2030,
	whole_year: true,
	counted_by: null,
	typed: false,
	lines: [line('line-food', 'cat-food', '1000')],
	before: [''],
	compared: '2029',
	previous: [{ category_id: 'cat-salary', text: '5,000 USD', currency: 'USD' }],
	categories: [
		category('cat-salary', 'Salary', 'income'),
		category('cat-food', 'Food', 'spending')
	],
	types: [
		{ value: 'income', label: 'Income', counts_as: [] },
		{ value: 'spending', label: 'Spending', counts_as: [] }
	],
	totals: [{ kind: 'spending', text: '1,000 CAD' }]
};

const sent = (calls: ReturnType<typeof fakeCore>, cmd: string) =>
	vi.waitFor(() => {
		const call = calls.find((c) => c.cmd === cmd);
		expect(call).toBeDefined();
		return call!;
	});

test('shows the year before and saves only the lines filled in', async () => {
	const calls = fakeCore({
		income_section_editor: editor,
		income_year_totals: editor.totals,
		save_income_section_lines: null
	});
	render(IncomeSectionEditor);

	const salary = await screen.findByLabelText('Salary amount');
	expect(screen.getByText('5,000 USD')).toBeInTheDocument();
	expect(screen.getByLabelText('Salary currency')).toHaveValue('USD');
	await fireEvent.input(salary, { target: { value: '6000' } });
	// Emptied: sent so that the core deletes it.
	await fireEvent.input(screen.getByLabelText('Food amount'), { target: { value: '' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	const saved = await sent(calls, 'save_income_section_lines');
	expect(saved.args).toEqual({
		section,
		shownSection: section,
		shown: editor.lines,
		lines: [
			{ ...editor.lines[0], amount: '' },
			{ ...line('', 'cat-salary', '6000'), currency: 'USD' }
		]
	});
});

test('adds a dated payment, and marks a typed year and a refused amount', async () => {
	const calls = fakeCore({
		income_section_editor: { ...editor, typed: true },
		income_year_totals: editor.totals,
		save_income_section_lines: () => {
			throw { field: '1.amount', message: '"x" is not a number' };
		}
	});
	render(IncomeSectionEditor);

	expect(await screen.findByText(/typed totals/)).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Add a row to Food' }));
	expect(screen.getByLabelText('Food 2 to')).toBeDisabled();
	expect(screen.getByLabelText('Food 2 to')).toHaveValue('2030-12-31');
	await fireEvent.click(screen.getByLabelText('Food 2 whole year'));
	expect(screen.getByLabelText('Food 2 from')).toBeEnabled();
	await fireEvent.input(screen.getByLabelText('Food 2 amount'), { target: { value: 'x' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	await sent(calls, 'save_income_section_lines');
	expect(await screen.findByRole('alert')).toHaveTextContent('is not a number');
	expect(screen.getByLabelText('Food 2 amount')).toHaveAttribute('aria-invalid', 'true');
});

test('adds a category with amounts unsaved, and keeps them', async () => {
	let current = editor;
	const calls = fakeCore({
		income_section_editor: () => current,
		income_year_totals: editor.totals,
		save_income_category: () => {
			const added = category('cat-travel', 'Travel', 'spending');
			current = { ...editor, categories: [...editor.categories, added] };
			return null;
		},
		save_income_section_lines: null
	});
	render(IncomeSectionEditor);

	await fireEvent.input(await screen.findByLabelText('Salary amount'), {
		target: { value: '6000' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add a Spending category' }));
	expect(screen.getByRole('button', { name: 'Edit category Food' })).toBeDisabled();
	await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Travel' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save category' }));

	await fireEvent.input(await screen.findByLabelText('Travel amount'), {
		target: { value: '50' }
	});
	expect(screen.getByLabelText('Salary amount')).toHaveValue('6000');
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	const saved = await sent(calls, 'save_income_section_lines');
	expect(saved.args.shown).toEqual(editor.lines);
	expect(saved.args.lines).toHaveLength(3);
});

test('counts what is left and removes a stored row', async () => {
	const row = (id: string, note: string, amount: string) => ({
		...line(id, 'cat-food', amount),
		note
	});
	const lines = [row('one', 'Groceries', ''), row('two', 'Cafes', '')];
	const calls = fakeCore({
		income_section_editor: { ...editor, lines, before: ['70 CAD', ''] },
		income_year_totals: editor.totals,
		save_income_section_lines: null
	});
	render(IncomeSectionEditor);

	expect(await screen.findByText('0 of 2 filled in', { selector: 'strong' })).toBeInTheDocument();
	expect(screen.getByText('70 CAD')).toBeInTheDocument();
	await fireEvent.input(screen.getByLabelText('Food 1 amount'), { target: { value: '0' } });
	expect(screen.getByText('1 of 2 filled in', { selector: 'strong' })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: "Show only what's left" }));
	expect(screen.queryByLabelText('Salary amount')).not.toBeInTheDocument();
	// Typing into a row doesn't take it off the page.
	await fireEvent.input(screen.getByLabelText('Food 2 amount'), { target: { value: '1' } });
	expect(screen.getByLabelText('Food 2 amount')).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Remove Food 2' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	const saved = await sent(calls, 'save_income_section_lines');
	// The removed row is left out, which deletes it.
	expect(saved.args.lines).toEqual([row('one', 'Groceries', '0')]);
});

test('makes a section from another, and holds the switch while unsaved', async () => {
	const calls = fakeCore({
		income_section_editor: editor,
		income_year_totals: editor.totals,
		new_income_section: 'sec-q1'
	});
	render(IncomeSectionEditor);

	await fireEvent.click(await screen.findByRole('button', { name: 'Copy from…' }));
	expect(screen.getByLabelText('Copy from')).toHaveValue('sec-2030');
	// Nothing can be typed below that making the section would lose.
	let within: HTMLElement | null = screen.getByLabelText('Salary amount');
	// jsdom keeps `inert` as a property only.
	while (within && !within.inert) within = within.parentElement;
	expect(within).not.toBeNull();
	await fireEvent.input(screen.getByLabelText('Section name', { selector: 'form input' }), {
		target: { value: '2030-Q1' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Create' }));
	const made = await sent(calls, 'new_income_section');
	expect(made.args.copyFrom).toBe('sec-2030');
	expect(made.args.section).toMatchObject({ name: '2030-Q1', counted: true });

	await vi.waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'income_section_editor')).toHaveLength(2)
	);
	await new Promise((done) => setTimeout(done));
	await fireEvent.input(screen.getByLabelText('Salary amount'), { target: { value: '1' } });
	expect(screen.getByRole('button', { name: '2029' })).toBeDisabled();
	expect(screen.getByRole('button', { name: '+ New section' })).toBeDisabled();
});
