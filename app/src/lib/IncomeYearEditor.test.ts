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
	date: '2030-12-31',
	category_id,
	amount,
	currency: 'CAD',
	rate: '',
	source: '',
	note: '',
	whole_year: true
});

const editor: IncomeEditor = {
	year: 2030,
	so_far: true,
	typed: false,
	lines: [line('line-food', 'cat-food', '1000')],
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
			{ ...line('', 'cat-salary', '6000'), date: '', currency: 'USD' }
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
	await fireEvent.click(screen.getByRole('button', { name: 'More for Food' }));
	await fireEvent.click(screen.getByRole('button', { name: '+ Add another payment to Food' }));
	expect(screen.getByLabelText('Food 2 date')).toHaveValue('2030-06-30');
	await fireEvent.input(screen.getByLabelText('Food 2 2030'), { target: { value: 'x' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

	await sent(calls, 'save_income_year_lines');
	expect(await screen.findByRole('alert')).toHaveTextContent('is not a number');
	expect(screen.getByLabelText('Food 2 2030')).toHaveAttribute('aria-invalid', 'true');
});

test('holds categories back while something typed is unsaved', async () => {
	fakeCore({ income_year_editor: editor, income_year_totals: editor.totals });
	render(IncomeYearEditor, { year: 2030, onclose: () => {} });

	await screen.findByLabelText('Salary 2030');
	const categories = screen.getByRole('button', { name: 'Edit categories' });
	expect(categories).toBeEnabled();
	await fireEvent.change(screen.getByLabelText('Salary currency'), { target: { value: 'CAD' } });
	expect(categories).toBeDisabled();
});
