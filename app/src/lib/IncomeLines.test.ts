import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import IncomeLines from './IncomeLines.svelte';
import type { IncomeLineInput, IncomeLinesScreen } from './bindings.ts';
import { fakeCore } from './testing.ts';

// All figures are made up.

// ECharts can't draw in jsdom.
vi.mock('./echarts.ts', () => ({
	createChart: () => ({ setOption() {}, resize() {}, dispose() {}, onClick() {} })
}));

afterEach(() => clearMocks());

const blank: IncomeLineInput = {
	id: '',
	year: '2030',
	date: '2030-06-30',
	category_id: '',
	amount: '',
	currency: 'CAD',
	rate: '',
	source: '',
	note: '',
	whole_year: false,
	reversed: false
};
const form = { ...blank, id: 'line-1', category_id: 'cat-food', amount: '1000' };

const shown: IncomeLinesScreen = {
	currency: 'CAD',
	years: [2030],
	year: 2030,
	rows: [
		{
			category: 'Food',
			type_label: 'Spending',
			amount: '1,000',
			negative: false,
			currency: 'CAD',
			rate: '',
			rate_muted: true,
			converted: '1,000',
			date: '2030-06-30',
			source: '',
			note: '',
			form
		}
	],
	categories: [
		{
			form: {
				id: 'cat-food',
				name: 'Food',
				kind: 'spending',
				counts_as: 'none',
				direction: 'out'
			},
			type_label: 'Spending',
			counts_as_label: 'Nothing',
			reverse_label: 'Money back',
			first: true,
			last: true,
			has_lines: true
		}
	],
	types: [{ value: 'spending', label: 'Spending', counts_as: [{ value: 'none', label: 'Nothing' }] }],
	flow: null,
	rental: null,
	blank,
	note: null
};

const sent = (calls: ReturnType<typeof fakeCore>, cmd: string) =>
	vi.waitFor(() => {
		const call = calls.find((c) => c.cmd === cmd);
		expect(call).toBeDefined();
		return call!;
	});

test('adds a line, edits one and asks before deleting', async () => {
	const calls = fakeCore({
		income_lines_screen: shown,
		save_income_line: 2030,
		delete_income_line: null
	});
	render(IncomeLines);

	await fireEvent.click(await screen.findByRole('button', { name: 'Add a line' }));
	await fireEvent.change(screen.getByLabelText('Category'), { target: { value: 'cat-food' } });
	await fireEvent.input(screen.getByLabelText('Amount ($)'), { target: { value: '250' } });
	await fireEvent.click(screen.getByLabelText('Whole year total'));
	await fireEvent.click(screen.getByLabelText('Money back'));
	await fireEvent.click(screen.getByRole('button', { name: 'Save line' }));
	const added = await sent(calls, 'save_income_line');
	expect(added.args).toEqual({
		line: { ...blank, category_id: 'cat-food', amount: '250', whole_year: true, reversed: true },
		shown: null
	});

	calls.length = 0;
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit Food 1,000' }));
	await fireEvent.input(screen.getByLabelText('Amount ($)'), { target: { value: '1200' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save line' }));
	const changed = await sent(calls, 'save_income_line');
	expect(changed.args).toEqual({ line: { ...form, amount: '1200' }, shown: form });

	await fireEvent.click(await screen.findByRole('button', { name: 'Delete Food 1,000' }));
	expect(calls.some((c) => c.cmd === 'delete_income_line')).toBe(false);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	expect((await sent(calls, 'delete_income_line')).args).toEqual({ id: 'line-1' });
});

test('creates the starting categories for the first line, and edits categories', async () => {
	const empty = { ...shown, years: [], year: null, rows: [], categories: [] };
	let started = false;
	const calls = fakeCore({
		income_lines_screen: () => (started ? { ...empty, categories: shown.categories } : empty),
		add_starter_categories: () => {
			started = true;
			return null;
		},
		save_income_category: null
	});
	render(IncomeLines);
	expect(await screen.findByText('No lines yet.')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Add a line' }));
	await sent(calls, 'add_starter_categories');
	expect(await screen.findByRole('option', { name: 'Food' })).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Edit categories' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Add a category' }));
	await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Travel' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save category' }));
	expect((await sent(calls, 'save_income_category')).args).toEqual({
		category: { id: '', name: 'Travel', kind: 'spending', counts_as: 'none', direction: 'out' },
		shown: null
	});
});

test('shows a diagram for each part of the year that has one', async () => {
	const box = { id: 'income', name: 'Income', column: 1, tone: 'source', value: '1', text: '1' };
	const diagram = { boxes: [box], bands: [] };
	fakeCore({
		income_lines_screen: { ...shown, flow: diagram, rental: diagram },
		fetch_income_rates: { saved: false, error: null }
	});
	render(IncomeLines);
	expect(
		await screen.findByRole('img', { name: "Where 2030's money came from and went" })
	).toBeDefined();
	expect(screen.getByRole('img', { name: 'Rental' })).toBeDefined();
});
