import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Retirement from './Retirement.svelte';
import type { RetirementScreen } from './bindings.ts';
import { fakeCore } from './testing.ts';

afterEach(() => clearMocks());

const form = { id: 'l1', name: 'Basics', income: '12000', monthly: '900' };

const shown: RetirementScreen = {
	currency: 'CAD',
	missing_rate: null,
	levels: [
		{ id: 'l1', name: 'Basics', income: '$12,000', monthly: '$900', form, status: 'Cash Only', rank: 0, progress: [{ name: 'RE Bonus', pct: '40' }] }
	],
	current: { yearly: '$17,000', monthly: '$1,417', cash: '$15,000', savings: '$17,000', pensions: null },
	steps: [
		{
			name: 'Cash income only',
			detail: '3% on Savings ($500k)',
			total: '$15,000',
			added: '',
			extra_pct: '0',
			before_pct: '0',
			total_pct: '50',
			required: '$2M',
			used: '400.00%'
		}
	],
	marks: [{ name: 'Basics', amount: '$12k', pct: '40' }],
	desired_income: '60,000',
	milestones: [{ name: 'Plenty', required: '$2M', pct: '25' }],
	milestone_note: '',
	net_worth: '$500,000',
	sources: [
		{
			id: 's1',
			name: 'Savings',
			note: '',
			kind: 'investment',
			value: '$500,000',
			bar_pct: '100',
			total_rate: '4',
			cash_rate: '3',
			counted: [true, true, true, true]
		}
	],
	unplaced: null,
	classes: [{ id: 'c1', name: 'Cash', parent: null, source_id: 's1' }],
	moved: [],
	accounts: [],
	incomes: [],
	income_total: null,
	ages: [],
	age: null,
	birth_year: '',
	inflation: '2'
};

function core(extra: Record<string, unknown> = {}) {
	return fakeCore({ retirement_screen: shown, ...extra });
}

test('adds, changes and deletes a level', async () => {
	const calls = core({
		save_retirement_level: (args: Record<string, unknown>) => {
			const input = args.input as { income: string };
			if (!input.income) throw { field: 'income', message: 'enter an amount' };
			return null;
		},
		delete_retirement_level: null
	});
	render(Retirement);
	await screen.findByRole('button', { name: 'Edit Basics' });

	await fireEvent.click(screen.getByRole('button', { name: 'Add level' }));
	const adding = screen.getByRole('form', { name: 'Add level' });
	await fireEvent.input(within(adding).getByLabelText('Name'), { target: { value: 'Plenty' } });
	await fireEvent.click(within(adding).getByRole('button', { name: 'Save' }));
	expect(await within(adding).findByRole('alert')).toHaveTextContent('enter an amount');

	await fireEvent.click(within(adding).getByRole('button', { name: 'Cancel' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete Basics' }));
	expect(screen.getByText('Delete this level?')).toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'delete_retirement_level')).toBe(false);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'delete_retirement_level', args: { id: 'l1' } })
	);
});

test('saves the sources, their classes and the desired income', async () => {
	const calls = core({ save_retirement_sources: null, save_desired_income: null });
	render(Retirement);

	const income = await screen.findByLabelText('Required NW for a desired income of');
	await fireEvent.input(income, { target: { value: '70000' } });
	await fireEvent.change(income);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'save_desired_income', args: { income: '70000', shown: shown.desired_income, currency: 'CAD' } })
	);

	await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
	const edit = screen.getByRole('form', { name: 'Edit sources' });
	await fireEvent.input(within(edit).getByLabelText('Total rate'), { target: { value: '5' } });
	await fireEvent.click(within(edit).getByRole('button', { name: 'Save' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_retirement_sources',
			args: {
				edit: {
					sources: [
						{
							id: 's1',
							key: 's1',
							name: 'Savings',
							note: '',
							kind: 'investment',
							total_rate: '5',
							cash_rate: '3'
						}
					],
					classes: [{ class_id: 'c1', source: 's1' }],
					home: []
				}
			}
		})
	);
});

test('leads with the current retirement income', async () => {
	core();
	render(Retirement);
	const now = await screen.findByRole('region', { name: 'Current retirement income' });
	expect(now).toHaveTextContent('$17,000a year');
	expect(now).toHaveTextContent('$1,417 a month before tax');
	expect(now).toHaveTextContent('Cash income only: $15,000 a year');
	expect(screen.getByRole('meter', { name: 'RE Bonus' })).toHaveAttribute('aria-valuenow', '40');
});

test('names the classes to check', async () => {
	core({ retirement_screen: { ...shown, moved: ['Cash', 'US equity'] } });
	render(Retirement);
	expect(await screen.findByText('Check the sources of: Cash, US equity.')).toBeInTheDocument();
});

const pension = {
	id: 'p1',
	name: 'Company pension',
	amount: '$20,000',
	start_age: 60,
	end_age: null,
	indexed: true,
	counts: null,
	form: {
		id: 'p1',
		name: 'Company pension',
		amount: '20000',
		currency: 'CAD',
		start_age: '60',
		end_age: '',
		indexed: true
	}
};

test('switches to the age a pension starts', async () => {
	const calls = core({
		retirement_screen: (args: Record<string, unknown>) => ({
			...shown,
			incomes: [pension],
			ages: [60],
			age: args.age,
			birth_year: '1980'
		})
	});
	render(Retirement);
	await fireEvent.click(await screen.findByRole('button', { name: 'From 60' }));
	expect(
		await screen.findByRole('region', { name: 'Retirement income from age 60' })
	).toBeInTheDocument();
	expect(screen.getByRole('columnheader', { name: 'Counted at 60' })).toBeInTheDocument();
	expect(calls).toContainEqual({ cmd: 'retirement_screen', args: { age: 60 } });
});

test('adds and deletes a pension', async () => {
	const calls = core({
		retirement_screen: { ...shown, incomes: [pension] },
		save_retirement_income: null,
		delete_retirement_income: null
	});
	render(Retirement);
	expect(await screen.findByText('Add your birth year to count these.')).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Add income' }));
	const form = screen.getByRole('form', { name: 'Add income' });
	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'CPP' } });
	await fireEvent.input(within(form).getByLabelText('Amount a year'), {
		target: { value: '12000' }
	});
	await fireEvent.input(within(form).getByLabelText('Starts at age'), { target: { value: '65' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_retirement_income',
			args: {
				input: {
					id: '',
					name: 'CPP',
					amount: '12000',
					currency: 'CAD',
					start_age: '65',
					end_age: '',
					indexed: true
				}
			}
		})
	);

	await fireEvent.click(screen.getByRole('button', { name: 'Delete Company pension' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'delete_retirement_income', args: { id: 'p1' } })
	);
});
