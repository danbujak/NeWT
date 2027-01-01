import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Income from './Income.svelte';
import type { IncomeScreen } from './bindings.ts';
import { fakeCore } from './testing.ts';

afterEach(() => clearMocks());

const cell = (text: string) => ({ text, negative: false, muted: false });
const form = { year: '2030', usd_rate: '', figures: { salary: '100000' } };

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
	enter: [
		{ year: 2030, started: true },
		{ year: 2031, started: false }
	],
	note: null
};

test('edits the typed figures and adds a past year', async () => {
	const calls = fakeCore({ income_screen: shown, save_income_years: null });
	render(Income);
	expect(await screen.findByText('100,000')).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Edit typed totals' }));
	await fireEvent.input(screen.getByLabelText('Gross income Salary 2030'), {
		target: { value: '120000' }
	});
	expect(screen.queryByLabelText('Gross income Growth 2030')).toBeNull();

	await fireEvent.click(screen.getByRole('button', { name: 'Add a past year' }));
	await fireEvent.input(screen.getByLabelText('Year'), {
		target: { value: '2030' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add' }));
	expect(screen.getByText('2030 is already there')).toBeInTheDocument();
	await fireEvent.input(screen.getByLabelText('Year'), {
		target: { value: '2029' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add' }));
	await fireEvent.input(screen.getByLabelText('Gross income Salary 2029'), {
		target: { value: '90000' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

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
	const calls = fakeCore({ income_screen: shown, delete_income_figures: null });
	render(Income);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit typed totals' }));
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
