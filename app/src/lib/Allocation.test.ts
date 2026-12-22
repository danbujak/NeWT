import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import type { AllocationScreen } from './bindings.ts';
import {
	allocationIn,
	allocationScreen,
	allocationScreenUsd,
	amount,
	fakeCore
} from './testing.ts';
import Allocation from './Allocation.svelte';

afterEach(() => clearMocks());

function core(over: Record<string, unknown> = {}) {
	return fakeCore({
		dashboard_currency: 'CAD',
		set_dashboard_currency: null,
		allocation_screen: (args: Record<string, unknown>) =>
			args.displayCurrency === 'USD' ? allocationScreenUsd : allocationScreen,
		...over
	});
}

test('shows the summary and the rows, with second-level classes indented', async () => {
	core();
	render(Allocation);
	expect(await screen.findByText(/Net worth today/)).toHaveTextContent(
		'Net worth today: 1,000.00 CAD'
	);
	const rows = screen.getAllByRole('row');
	// Header, five classes, total.
	expect(rows).toHaveLength(7);
	const equities = screen.getByRole('cell', { name: 'Equities' });
	const us = screen.getByRole('cell', { name: 'US equity' });
	expect(equities.style.paddingLeft).toBe('8px');
	expect(us.style.paddingLeft).toBe('28px');
	const usRow = us.closest('tr')!;
	expect(usRow).toHaveTextContent('525.00 CAD');
	expect(usRow).toHaveTextContent('75.0%');
	expect(within(usRow).getByTitle('of Equities')).toBeInTheDocument();
	expect(within(equities.closest('tr')!).getByTitle('of net worth')).toBeInTheDocument();
	const total = screen.getByRole('cell', { name: 'Total' }).closest('tr')!;
	expect(total).toHaveTextContent('1,000.00 CAD');
	// Unclassified is last before the total, with its hint.
	expect(rows[5]).toHaveTextContent('Unclassified');
	expect(screen.getByRole('status')).toHaveTextContent(/no asset class covers yet/);
	expect(
		within(screen.getByRole('status')).getByRole('link', { name: 'Accounts' })
	).toHaveAttribute('href', '/accounts');
});

test('a negative amount is red and a missing share is a dash', async () => {
	const base = allocationIn('CAD');
	const negative: AllocationScreen = {
		...base,
		net_worth: amount('-200.00'),
		has_unclassified: false,
		rows: [
			{
				label: 'Real estate',
				depth: 0,
				parent_label: null,
				amount: amount('-200.00'),
				share: null,
				share_text: null
			}
		]
	};
	core({ allocation_screen: negative });
	render(Allocation);
	const row = (await screen.findByRole('cell', { name: 'Real estate' })).closest('tr')!;
	expect(within(row).getByText('-200.00 CAD')).toHaveClass('down');
	expect(within(row).getByLabelText('No share')).toHaveTextContent('–');
	expect(screen.queryByRole('status')).not.toBeInTheDocument();
});

test('says so when there is nothing to show', async () => {
	core({
		allocation_screen: { ...allocationScreen, rows: [], has_unclassified: false }
	});
	render(Allocation);
	expect(await screen.findByText('Nothing to show on this date.')).toBeInTheDocument();
	expect(screen.queryByRole('table')).not.toBeInTheDocument();
});

test('shows the missing-rate message and no table, and the snapshot dates can still be picked', async () => {
	core({
		allocation_screen: {
			...allocationScreen,
			net_worth: null,
			missing_rate: 'No USD to CAD rate on or before 2026-12-20.',
			rows: [],
			has_unclassified: false
		}
	});
	render(Allocation);
	expect(await screen.findByRole('alert')).toHaveTextContent(
		'No USD to CAD rate on or before 2026-12-20.'
	);
	expect(screen.queryByRole('table')).not.toBeInTheDocument();
	const select = screen.getByRole('combobox', { name: 'Date' });
	expect(
		within(select)
			.getAllByRole('option')
			.map((o) => o.textContent)
	).toEqual(['Today', '2026-09-30']);
});

test('shows a failed read as an alert with no table', async () => {
	core({
		allocation_screen: () => {
			throw { field: 'date', message: 'Pick today or an earlier date.' };
		}
	});
	render(Allocation);
	expect(await screen.findByRole('alert')).toHaveTextContent('Pick today or an earlier date.');
	expect(screen.queryByRole('table')).not.toBeInTheDocument();
});

test('an older answer that arrives late is ignored', async () => {
	const pending: ((v: AllocationScreen) => void)[] = [];
	core({
		allocation_screen: () =>
			new Promise<AllocationScreen>((resolve) => {
				pending.push(resolve);
			})
	});
	render(Allocation);
	await waitFor(() => expect(pending).toHaveLength(1));
	pending[0](allocationScreen);
	await screen.findByRole('table');
	// Two loads in flight: the snapshot in CAD, then USD. USD answers first.
	await fireEvent.change(screen.getByRole('combobox', { name: 'Date' }), {
		target: { value: '2026-09-30' }
	});
	await waitFor(() => expect(pending).toHaveLength(2));
	await fireEvent.click(screen.getByRole('button', { name: 'USD' }));
	await waitFor(() => expect(pending).toHaveLength(3));
	pending[2](allocationScreenUsd);
	expect((await screen.findAllByText(/1,000.00 USD/)).length).toBeGreaterThan(0);
	pending[1](allocationScreen);
	await new Promise((r) => setTimeout(r, 20));
	expect(screen.queryAllByText(/1,000.00 CAD/)).toHaveLength(0);
});

test('lists Today then the snapshot dates, and asks for the one picked', async () => {
	const calls = core();
	render(Allocation);
	await screen.findByRole('table');
	const select = screen.getByRole('combobox', { name: 'Date' });
	expect(
		within(select)
			.getAllByRole('option')
			.map((o) => o.textContent)
	).toEqual(['Today', '2026-09-30']);
	await fireEvent.change(select, { target: { value: '2026-09-30' } });
	await screen.findByRole('table');
	const asked = calls.filter((c) => c.cmd === 'allocation_screen');
	expect(asked[0].args).toEqual({ date: null, displayCurrency: 'CAD' });
	expect(asked.at(-1)!.args).toEqual({ date: '2026-09-30', displayCurrency: 'CAD' });
});

test('switching currency saves it, and reloads in the new currency', async () => {
	const calls = core();
	render(Allocation);
	await screen.findByRole('table');
	await fireEvent.click(screen.getByRole('button', { name: 'USD' }));
	expect((await screen.findAllByText(/1,000.00 USD/)).length).toBeGreaterThan(0);
	expect(calls.find((c) => c.cmd === 'set_dashboard_currency')?.args).toEqual({
		currency: 'USD'
	});
});

test('opens in the currency saved for the dashboard', async () => {
	const calls = core({ dashboard_currency: 'USD' });
	render(Allocation);
	await screen.findByRole('table');
	expect(screen.getByRole('button', { name: 'USD' })).toHaveAttribute('aria-pressed', 'true');
	expect(calls.find((c) => c.cmd === 'allocation_screen')?.args).toEqual({
		date: null,
		displayCurrency: 'USD'
	});
});
