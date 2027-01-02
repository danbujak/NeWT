import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Retirement from './Retirement.svelte';
import type { RetirementScreen } from './bindings.ts';
import { fakeCore } from './testing.ts';

afterEach(() => {
	clearMocks();
	localStorage.clear();
});

const form = { id: 'l1', name: 'Basics', income: '12000', monthly: '900' };

const shown: RetirementScreen = {
	currency: 'CAD',
	missing_rate: null,
	levels: [
		{ id: 'l1', name: 'Basics', income: '$12,000', monthly: '$900', form, status: 'Cash Only', rank: 0, progress: [{ name: 'RE Bonus', pct: '40' }] }
	],
	current: { yearly: '$17,000', monthly: '$1,417', savings: '$17,000', pensions: null, later: { age: 65, yearly: '$29,000' } },
	steps: [
		{ name: 'Cash income only', detail: '3% on Savings ($500k)', total: '$15,000', added: '' }
	],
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
			cash_rate: '3'
		}
	],
	unplaced: null,
	classes: [{ id: 'c1', name: 'Cash', parent: null, source_id: 's1' }],
	moved: [],
	accounts: [],
	incomes: [],
	income_total: null,
	birth_year: '',
	inflation: '2'
};

/** Opens Setup, which starts closed. */
async function openSetup() {
	const summary = await screen.findByRole('heading', { name: /^Setup:/ });
	const details = summary.closest('details')!;
	if (!details.open) {
		details.open = true;
		await fireEvent(details, new Event('toggle'));
	}
	return details;
}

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

test('saves the sources and their classes', async () => {
	const calls = core({ save_retirement_sources: null });
	render(Retirement);
	await openSetup();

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
	expect(now).toHaveTextContent('With pensions from 65: $29,000 a year.');
	expect(now).toHaveTextContent('Cash income only $15,000');
	expect(screen.getByRole('meter', { name: 'RE Bonus' })).toHaveAttribute('aria-valuenow', '40');
});

test('keeps Setup closed, with the notes that need action on its heading', async () => {
	core({ retirement_screen: { ...shown, moved: ['Cash', 'US equity'] } });
	const first = render(Retirement);
	const heading = await screen.findByRole('heading', { name: /^Setup:/ });
	const details = heading.closest('details')!;
	expect(details.open).toBe(false);
	expect(
		within(details.querySelector('summary')!).getByText('Check the sources of: Cash, US equity.')
	).toBeInTheDocument();

	await openSetup();
	first.unmount();
	render(Retirement);
	const again = await screen.findByRole('heading', { name: /^Setup:/ });
	expect(again.closest('details')!.open).toBe(true);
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

test('adds and deletes a pension', async () => {
	const calls = core({
		retirement_screen: { ...shown, incomes: [pension] },
		save_retirement_income: null,
		delete_retirement_income: null
	});
	render(Retirement);
	const setup = await openSetup();
	expect(
		within(setup).getByRole('status')
	).toHaveTextContent('Add your birth year to count these.');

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
