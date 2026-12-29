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
import CurrencySwitch from './CurrencySwitch.svelte';

afterEach(() => clearMocks());

function core(over: Record<string, unknown> = {}) {
	let code = 'CAD';
	return fakeCore({
		dashboard_currency: () => code,
		set_dashboard_currency: (args: { currency: string }) => {
			code = args.currency;
			return null;
		},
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
	// Header, five classes, the group's caption, total.
	expect(rows).toHaveLength(8);
	expect(screen.getByRole('cell', { name: 'Within Equities: % of Equities' })).toBeInTheDocument();
	const equities = screen.getByRole('cell', { name: 'Equities' });
	// Only the top-level classes are highlighted.
	expect(equities.closest('tr')).toHaveClass('grp');
	expect(screen.getByRole('cell', { name: 'US equity' }).closest('tr')).not.toHaveClass('grp');
	const us = screen.getByRole('cell', { name: 'US equity' });
	expect(equities.style.paddingLeft).toBe('8px');
	expect(us.style.paddingLeft).toBe('28px');
	const usRow = us.closest('tr')!;
	expect(usRow).toHaveTextContent('525.00');
	expect(usRow).toHaveTextContent('75.0%');
	expect(within(usRow).getByTitle('of Equities')).toBeInTheDocument();
	expect(within(equities.closest('tr')!).getByTitle('of net worth')).toBeInTheDocument();
	const total = screen.getByRole('cell', { name: 'Total' }).closest('tr')!;
	expect(total).toHaveTextContent('1,000.00');
	expect(total).toHaveTextContent('100.0%');
	expect(screen.getAllByRole('columnheader').map((h) => h.textContent)).toEqual([
		'Class',
		'Amount (CAD)',
		'Actual %'
	]);
	// Unclassified is last before the total, with its hint.
	expect(rows[6]).toHaveTextContent('Unclassified');
	expect(screen.getByRole('status')).toHaveTextContent(/Some value has no asset class/);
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
				share_text: null,
				target_share_text: null,
				target_amount: null,
				gauge: null,
				to_move: null,
				parts: [],
				estimated: false
			}
		]
	};
	core({ allocation_screen: negative });
	render(Allocation);
	const row = (await screen.findByRole('cell', { name: 'Real estate' })).closest('tr')!;
	expect(within(row).getByText('-200.00')).toHaveClass('down');
	expect(within(row).getByLabelText('No share')).toHaveTextContent('–');
	// No shares, so the total claims none.
	expect(screen.getByRole('cell', { name: 'Total' }).closest('tr')).not.toHaveTextContent('%');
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
	render(CurrencySwitch, { place: '' });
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
	render(CurrencySwitch, { place: '' });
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
	render(CurrencySwitch, { place: '' });
	render(Allocation);
	await screen.findByRole('table');
	expect(screen.getByRole('button', { name: 'USD' })).toHaveAttribute('aria-pressed', 'true');
	expect(calls.find((c) => c.cmd === 'allocation_screen')?.args).toEqual({
		date: null,
		displayCurrency: 'USD'
	});
});

test('clicking a class lists the accounts behind it, and again hides them', async () => {
	const base = allocationIn('CAD');
	base.rows[0].parts = [
		{ account_id: 'a2', account: 'Brokerage', holding: 'EXA', amount: amount('750.00'), estimated: false },
		{ account_id: 'a9', account: 'Margin loan', holding: null, amount: amount('-50.00'), estimated: false }
	];
	core({ allocation_screen: base });
	render(Allocation);
	const button = await screen.findByRole('button', { name: 'Equities' });
	// A row with nothing behind it has no button.
	expect(screen.queryByRole('button', { name: 'Cash' })).not.toBeInTheDocument();
	expect(button).toHaveAttribute('aria-expanded', 'false');
	await fireEvent.click(button);
	expect(button).toHaveAttribute('aria-expanded', 'true');
	const link = screen.getByRole('link', { name: 'Brokerage' });
	expect(link).toHaveAttribute('href', '/accounts/a2');
	expect(link.closest('tr')).toHaveTextContent('EXA');
	expect(link.closest('tr')).toHaveTextContent('750.00');
	const loan = screen.getByRole('link', { name: 'Margin loan' }).closest('tr')!;
	expect(within(loan).getByText('-50.00')).toHaveClass('down');
	await fireEvent.click(button);
	expect(screen.queryByRole('link', { name: 'Brokerage' })).not.toBeInTheDocument();
});

// --- Targets (spec 023) -----------------------------------------------------

function withTargets(): AllocationScreen {
	const base = allocationIn('CAD');
	const rows = base.rows.map((r) => ({ ...r }));
	const set = (label: string, target: string, value: string, move: string) => {
		const r = rows.find((x) => x.label === label)!;
		r.target_share_text = target;
		r.target_amount = amount(value);
		r.to_move = amount(move);
		r.gauge =
			move === '0.00'
				? { fill: '1', status: 'on', text: '100% of target', off: 'On target' }
				: move.startsWith('-')
					? { fill: '1.06', status: 'over', text: '106% of target', off: '6% over' }
					: { fill: '0.93', status: 'near', text: '93% of target', off: '7% under' };
	};
	set('Equities', '75.0%', '750.00', '50.00');
	set('US equity', '80.0%', '560.00', '-35.00');
	set('Cash', '25.0%', '250.00', '0.00');
	return {
		...base,
		rows,
		has_untargeted_value: true,
		targets: { effective_on: '2026-01-01', notes: 'Plan A' },
		target_sets: [
			{
				id: 'set-2',
				effective_on: '2026-01-01',
				notes: 'Plan A',
				summary: 'Equities 75%, Cash 25%',
				in_force_today: true
			},
			{
				id: 'set-1',
				effective_on: '2025-01-01',
				notes: null,
				summary: 'Equities 100%',
				in_force_today: false
			}
		]
	};
}

test('without targets the two columns are hidden and the hint shows', async () => {
	core();
	render(Allocation);
	await screen.findByRole('table');
	expect(screen.queryByRole('columnheader', { name: 'Actual / target' })).not.toBeInTheDocument();
	expect(
		screen.getByText(/No targets set\./)
	).toBeInTheDocument();
	expect(screen.queryByText('Target history')).not.toBeInTheDocument();
});

test('with targets: columns, signed moves, blanks, the note and the history', async () => {
	core({ allocation_screen: withTargets() });
	render(Allocation);
	expect(await screen.findByText(/Targets in force: set of 2026-01-01/)).toHaveTextContent('Plan A');
	// Money beside money, then percentage beside percentage and the bar.
	expect(screen.getAllByRole('columnheader').map((h) => h.textContent)).toEqual([
		'Class',
		'Amount (CAD)',
		'Target amount',
		'Target %',
		'To move (+ buy, − sell)',
		'Actual / target'
	]);
	const eq = screen.getByRole('cell', { name: 'Equities' }).closest('tr')!;
	expect(eq).toHaveTextContent('75.0%');
	expect(within(eq).getAllByRole('cell')[2]).toHaveTextContent('750.00');
	expect(eq).toHaveTextContent('+50.00');
	expect(within(eq).getByRole('img', { name: '93% of target, a little under' })).toHaveClass('near');
	expect(within(eq).getAllByRole('cell')[5]).toHaveTextContent('70.0% / 75.0%');
	const us = screen.getByRole('cell', { name: 'US equity' }).closest('tr')!;
	expect(us).toHaveTextContent('−35.00');
	// Up to add, down to take out, none at zero; the arrow takes the bar's colour.
	const move = (row: HTMLElement) => within(row).getAllByRole('cell')[4];
	const arrow = (row: HTMLElement) => move(row).querySelector('.move');
	expect(arrow(eq)).toHaveClass('near');
	expect(move(eq)).not.toHaveClass('up', 'down');
	expect(move(eq)).toHaveTextContent('▲ +50.00');
	expect(arrow(us)).toHaveClass('over');
	expect(move(us)).toHaveTextContent('▼ −35.00');
	const cash = move(screen.getByRole('cell', { name: 'Cash' }).closest('tr')!);
	expect(cash).not.toHaveClass('up', 'down');
	expect(cash.textContent).not.toMatch(/[▲▼]/);
	expect(within(us).getByRole('img', { name: '106% of target, over' })).toHaveClass('over');
	const total = screen.getByRole('cell', { name: 'Total' }).closest('tr')!;
	expect(within(total).getAllByRole('cell')[3]).toHaveTextContent('100.0%');
	// Zero is plain, and a class without a target is blank.
	expect(screen.getByRole('cell', { name: 'Cash' }).closest('tr')).not.toHaveTextContent('+0.00');
	const ca = screen.getByRole('cell', { name: 'Canadian equity' }).closest('tr')!;
	expect(within(eq).getAllByRole('cell')[3]).toHaveTextContent('75.0%');
	for (const i of [2, 4]) {
		expect(within(ca).getAllByRole('cell')[i].textContent?.trim()).toBe('');
	}
	expect(within(ca).queryByRole('img')).not.toBeInTheDocument();
	expect(within(ca).getAllByRole('cell')[5].textContent?.trim()).toBe('25.0% / –');
	expect(screen.getByRole('cell', { name: 'Total' }).closest('tr')).toHaveTextContent(
		'100.0% / 100.0%'
	);
	expect(screen.getByText(/Some value has no target/)).toBeInTheDocument();
	expect(screen.getByText('Target history')).toBeInTheDocument();
	expect(screen.getByText(/In force today/)).toBeInTheDocument();
	expect(screen.getByText('Equities 100%')).toBeInTheDocument();
});

test('deleting a set asks first, then deletes and reloads', async () => {
	let sets = withTargets();
	const calls = core({
		allocation_screen: () => sets,
		delete_targets: () => {
			sets = { ...sets, target_sets: sets.target_sets.slice(0, 1) };
			return null;
		}
	});
	render(Allocation);
	await fireEvent.click(await screen.findByRole('button', { name: 'Delete the targets of 2025-01-01' }));
	expect(screen.getByText(/Delete the targets from 2025-01-01\?/)).toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'delete_targets')).toBe(false);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await waitFor(() => expect(screen.queryByText('Equities 100%')).not.toBeInTheDocument());
	expect(calls.find((c) => c.cmd === 'delete_targets')!.args).toEqual({ id: 'set-1' });
});

test('estimated amounts read with ≈, down to the accounts behind them', async () => {
	const base = allocationIn('CAD');
	const rows = base.rows.map((row, i) =>
		i === 0
			? {
					...row,
					estimated: true,
					parts: [
						{
							account_id: 'a1',
							account: 'Brokerage',
							holding: null,
							amount: amount('700.00'),
							estimated: true
						}
					]
				}
			: row
	);
	core({ allocation_screen: () => ({ ...base, rows }) });
	render(Allocation);
	const row = (await screen.findByRole('cell', { name: 'Equities' })).closest('tr')!;
	expect(row).toHaveTextContent('≈ 700.00');
	expect(screen.getByText('≈ Estimate')).toBeInTheDocument();
	await fireEvent.click(within(row).getByRole('button', { name: 'Equities' }));
	expect(screen.getByRole('link', { name: 'Brokerage' }).closest('tr')).toHaveTextContent('≈');
});
