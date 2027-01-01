import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import IncomeYearEditor from './IncomeYearEditor.svelte';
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

const editor: IncomeEditor = {
	year: 2030,
	so_far: true,
	typed: false,
	lines: [line('line-food', 'cat-food', '1000')],
	before: [''],
	copy: [],
	copy_before: [],
	previous_year: 2029,
	previous: [{ category_id: 'cat-salary', text: '5,000 USD', currency: 'USD' }],
	categories: [
		category('cat-salary', 'Salary', 'income'),
		category('cat-food', 'Food', 'spending')
	],
	types: [
		{ value: 'income', label: 'Income', counts_as: [] },
		{ value: 'spending', label: 'Spending', counts_as: [] }
	],
	totals: [{ kind: 'spending', text: '1,000 CAD' }],
	payment_date: '2030-06-30'
};

const sent = (calls: ReturnType<typeof fakeCore>, cmd: string) =>
	vi.waitFor(() => {
		const call = calls.find((c) => c.cmd === cmd);
		expect(call).toBeDefined();
		return call!;
	});

test('shows the year before and saves only the lines filled in', async () => {
	const calls = fakeCore({
		income_year_editor: editor,
		income_year_totals: editor.totals,
		save_income_year_lines: null
	});
	const onclose = vi.fn();
	render(IncomeYearEditor, { year: 2030, onclose });

	const salary = await screen.findByLabelText('Salary 2030');
	expect(screen.getByText('5,000 USD')).toBeInTheDocument();
	expect(screen.getByLabelText('Salary currency')).toHaveValue('USD');
	await fireEvent.input(salary, { target: { value: '6000' } });
	// Emptied: sent so that the core deletes it.
	await fireEvent.input(screen.getByLabelText('Food 2030'), { target: { value: '' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	const saved = await sent(calls, 'save_income_year_lines');
	expect(saved.args).toEqual({
		year: 2030,
		shown: editor.lines,
		lines: [
			{ ...editor.lines[0], amount: '' },
			{ ...line('', 'cat-salary', '6000'), currency: 'USD' }
		]
	});
	await vi.waitFor(() => expect(onclose).toHaveBeenCalled());
});

test('adds a dated payment, and marks a typed year and a refused amount', async () => {
	const calls = fakeCore({
		income_year_editor: { ...editor, typed: true },
		income_year_totals: editor.totals,
		save_income_year_lines: () => {
			throw { field: '1.amount', message: '"x" is not a number' };
		}
	});
	render(IncomeYearEditor, { year: 2030, onclose: () => {} });

	expect(await screen.findByText(/typed totals/)).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Add a row to Food' }));
	expect(screen.getByLabelText('Food 2 to')).toBeDisabled();
	expect(screen.getByLabelText('Food 2 to')).toHaveValue('2030-12-31');
	await fireEvent.click(screen.getByLabelText('Food 2 whole year'));
	expect(screen.getByLabelText('Food 2 from')).toBeEnabled();
	await fireEvent.input(screen.getByLabelText('Food 2 2030'), { target: { value: 'x' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	await sent(calls, 'save_income_year_lines');
	expect(await screen.findByRole('alert')).toHaveTextContent('is not a number');
	expect(screen.getByLabelText('Food 2 2030')).toHaveAttribute('aria-invalid', 'true');
});

test('adds a category with amounts unsaved, and keeps them', async () => {
	let current = editor;
	const calls = fakeCore({
		income_year_editor: () => current,
		income_year_totals: editor.totals,
		save_income_category: () => {
			const added = category('cat-travel', 'Travel', 'spending');
			current = { ...editor, categories: [...editor.categories, added] };
			return null;
		},
		save_income_year_lines: null
	});
	render(IncomeYearEditor, { year: 2030, onclose: () => {} });

	await fireEvent.input(await screen.findByLabelText('Salary 2030'), {
		target: { value: '6000' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add a Spending category' }));
	expect(screen.getByRole('button', { name: 'Edit category Food' })).toBeDisabled();
	await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Travel' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save category' }));

	await fireEvent.input(await screen.findByLabelText('Travel 2030'), {
		target: { value: '50' }
	});
	expect(screen.getByLabelText('Salary 2030')).toHaveValue('6000');
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	const saved = await sent(calls, 'save_income_year_lines');
	expect(saved.args.shown).toEqual(editor.lines);
	expect(saved.args.lines).toHaveLength(3);
});

test('counts what is left, copies the year before and removes a row', async () => {
	const row = (id: string, note: string, amount: string) => ({
		...line(id, 'cat-food', amount),
		note
	});
	const calls = fakeCore({
		income_year_editor: {
			...editor,
			lines: [],
			before: [],
			copy: [row('', 'Groceries', ''), row('', 'Cafes', '')],
			copy_before: ['70 CAD', '']
		},
		income_year_totals: editor.totals,
		save_income_year_lines: null
	});
	render(IncomeYearEditor, { year: 2030, onclose: () => {} });

	await fireEvent.click(await screen.findByRole('button', { name: 'Copy 2029 rows' }));
	expect(screen.getByText('0 of 2 filled in', { selector: 'strong' })).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Copy 2029 rows' })).not.toBeInTheDocument();
	expect(screen.getByText('70 CAD')).toBeInTheDocument();

	await fireEvent.input(screen.getByLabelText('Food 1 2030'), { target: { value: '0' } });
	expect(screen.getByText('1 of 2 filled in', { selector: 'strong' })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: "Show only what's left" }));
	expect(screen.queryByLabelText('Salary 2030')).not.toBeInTheDocument();
	expect(screen.getByLabelText('Food 2 note')).toHaveValue('Cafes');
	// Typing into a row doesn't take it off the page.
	await fireEvent.input(screen.getByLabelText('Food 2 2030'), { target: { value: '1' } });
	expect(screen.getByLabelText('Food 2 2030')).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Remove Food 2' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	const saved = await sent(calls, 'save_income_year_lines');
	expect(saved.args.lines).toEqual([row('', 'Groceries', '0')]);
});
