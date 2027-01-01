import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { DashboardScreen } from './bindings.ts';
import {
	dashboardScreen,
	dashboardScreenUsd,
	emptyDashboard,
	fakeCore
} from './testing.ts';

// Replace ECharts so jsdom never runs it, and keep the options each chart
// was given.
const drawn = vi.hoisted(() => ({ options: [] as { option: unknown }[] }));
vi.mock('./echarts.ts', () => ({
	createChart: () => {
		const entry = { option: undefined as unknown };
		drawn.options.push(entry);
		return {
			setOption: (option: unknown) => {
				entry.option = option;
			},
			resize: () => {},
			dispose: () => {},
			onClick: () => {},
			onZoom: () => {}
		};
	}
}));

import Dashboard from './Dashboard.svelte';
import { goto } from '$app/navigation';
vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
import CurrencySwitch from './CurrencySwitch.svelte';
import { dataChanged } from './dataChanged.svelte.ts';

beforeEach(() => {
	drawn.options.length = 0;
});
afterEach(() => clearMocks());

function core(over: Record<string, unknown> = {}) {
	let code = 'CAD';
	return fakeCore({
		dashboard_currency: () => code,
		set_dashboard_currency: (args: { currency: string }) => {
			code = args.currency;
			return null;
		},
		dashboard_screen: (args: Record<string, unknown>) =>
			args.displayCurrency === 'USD' ? dashboardScreenUsd : dashboardScreen,
		...over
	});
}

test('shows the title, net worth, change since the snapshot and the growth figures', async () => {
	core();
	render(Dashboard);
	expect(
		await screen.findByRole('heading', {
			name: 'Your net worth is up 12% over the last year'
		})
	).toBeInTheDocument();
	expect(screen.getByText('As of 2026-12-20. Last snapshot 2026-12-01.')).toBeInTheDocument();
	expect(screen.getByText(/Net worth today/).parentElement).toHaveTextContent('301,000.00 CAD');
	expect(
		screen.getByText(/since the last snapshot \(2026-12-01\)/).parentElement
	).toHaveTextContent('+1,234.00 CAD');
	expect(screen.getByText('Since the snapshot before').parentElement).toHaveTextContent(
		'+5,000.00 CAD'
	);
	expect(screen.getByText('Over the year before').parentElement).toHaveTextContent('-3,000.00 CAD');
	expect(screen.getByText('Per month, all time').parentElement).toHaveTextContent(
		'Not enough history'
	);
});

test('the hover values switch is saved and turns the chart popup off', async () => {
	const saved: unknown[] = [];
	core({
		set_dashboard_hover_values: (args: { on: boolean }) => {
			saved.push(args.on);
			return null;
		}
	});
	render(Dashboard);
	const toggle = await screen.findByRole('switch', { name: 'Hover values' });
	expect(toggle).toBeChecked();
	await fireEvent.click(toggle);
	await waitFor(() => expect(saved).toEqual([false]));
	expect(
		drawn.options.some(
			({ option }) =>
				(option as { tooltip?: { showContent?: boolean } }).tooltip?.showContent === false
		)
	).toBe(true);
});

test('a failed save of the switch shows the error and goes back', async () => {
	core({
		set_dashboard_hover_values: () => {
			throw { field: null, message: 'Could not save the switch.' };
		}
	});
	render(Dashboard);
	const toggle = await screen.findByRole('switch', { name: 'Hover values' });
	await fireEvent.click(toggle);
	expect(await screen.findByRole('alert')).toHaveTextContent('Could not save the switch.');
	expect(toggle).toBeChecked();
});

test('the switch starts off when it was left off', async () => {
	core({ dashboard_screen: { ...dashboardScreen, hover_values: false } });
	render(Dashboard);
	expect(await screen.findByRole('switch', { name: 'Hover values' })).not.toBeChecked();
});

/** Opens the one-line missing-rate message at the top. */
async function openNotes() {
	const line = await screen.findByText('Some figures are left out: no exchange rate.');
	await fireEvent.click(
		within(line.closest<HTMLElement>('.note')!).getByRole('button', { name: 'Details…' })
	);
}

test('says Unavailable for each growth figure when a rate is missing', async () => {
	const unavailable: DashboardScreen = {
		...dashboardScreen,
		growth: {
			date: '2026-12-01',
			since_previous: null,
			over_year: null,
			per_month_2y: null,
			per_month_all_time: null,
			unavailable: true
		},
		notes: ['Growth figures need a USD to CAD rate on or before 2024-01-01.']
	};
	core({ dashboard_screen: unavailable });
	render(Dashboard);
	expect(await screen.findAllByText('Unavailable')).toHaveLength(4);
	await openNotes();
	expect(
		screen.getByText('Growth figures need a USD to CAD rate on or before 2024-01-01.')
	).toBeInTheDocument();
});

test('asks for a first snapshot when there is none', async () => {
	core({
		dashboard_screen: { ...dashboardScreen, growth: null, last_snapshot: null }
	});
	render(Dashboard);
	expect(
		await screen.findByText('Record a snapshot to track growth.')
	).toBeInTheDocument();
	expect(screen.getByText(/No snapshots yet/)).toBeInTheDocument();
});

test('lists every type and gives the ring only the positive assets', async () => {
	core();
	render(Dashboard);
	await screen.findByText("What it's made of");
	const rows = screen.getAllByRole('row').map((r) => r.textContent ?? '');
	expect(rows.some((r) => r.includes('Mortgage') && r.includes('-150,000.00'))).toBe(true);
	expect(rows.some((r) => r.includes('Property') && r.includes('100%'))).toBe(true);
	const totals = screen.getByText('Net worth', {
		selector: 'td'
	}).parentElement!;
	expect(totals).toHaveTextContent('301,000.00 CAD');
	const ring = drawn.options
		.map((o) => o.option as { series?: { type: string; data: { name: string }[] }[] })
		.find((o) => o.series?.[0]?.type === 'pie')!;
	expect(ring.series![0].data.map((d) => d.name)).toEqual(['Cash', 'Property']);
});

test('a row with loans taken off shows both figures and links to them', async () => {
	const base = structuredClone(dashboardScreen);
	const property = base.composition!.rows[1];
	property.less_loans = {
		assets: { ...property.value, text: '600,000.00' },
		owed: { ...property.value, text: '150,000.00' }
	};
	core({ dashboard_screen: () => base });
	render(Dashboard);
	expect(await screen.findByText('600,000.00 less 150,000.00 owed')).toBeInTheDocument();
	const made = within(screen.getByRole('heading', { name: "What it's made of" }).parentElement!);
	expect(made.getByRole('link', { name: 'Property' })).toHaveAttribute(
		'href',
		'/accounts?type=Property&loans=1'
	);
	expect(made.getByRole('link', { name: 'Cash' })).toHaveAttribute('href', '/accounts?type=Cash');
});

test('changing the range asks the core again and redraws the charts', async () => {
	const calls = core();
	render(Dashboard);
	const chart = await screen.findByRole('group', { name: 'Time range' });
	await fireEvent.click(within(chart).getByRole('button', { name: '3Y' }));
	await waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'dashboard_screen').at(-1)?.args).toEqual({
			range: '3y',
			trendsRange: 'all',
			displayCurrency: 'CAD'
		})
	);
	expect(within(chart).getByRole('button', { name: '3Y' })).toHaveAttribute('aria-pressed', 'true');
});

test('the Trends have their own range, apart from the large chart', async () => {
	const calls = core();
	render(Dashboard);
	const trends = await screen.findByRole('group', { name: 'Trends time range' });
	const chart = screen.getByRole('group', { name: 'Time range' });
	expect(within(trends).getByRole('button', { name: 'All' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	await fireEvent.click(within(trends).getByRole('button', { name: '1Y' }));
	await waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'dashboard_screen').at(-1)?.args).toEqual({
			range: 'all',
			trendsRange: '1y',
			displayCurrency: 'CAD'
		})
	);
	expect(within(trends).getByRole('button', { name: '1Y' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	expect(within(chart).getByRole('button', { name: 'All' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
});

test('each trend card has its chart and one short line', async () => {
	core();
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	expect(within(car).getByText('1,000.00 CAD now')).toBeInTheDocument();
	expect(within(car).getByText('150,000.00 CAD now')).toBeInTheDocument();
	expect(car.textContent).not.toMatch(/over this range/);
	expect(car.textContent).not.toMatch(/Today, by top-level asset class/);
});

test('the arrows wrap round at either end of the row', async () => {
	core();
	const scrollBy = vi.fn();
	const scrollTo = vi.fn();
	Element.prototype.scrollBy = scrollBy;
	Element.prototype.scrollTo = scrollTo;
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	// jsdom lays nothing out, so give the row a width: 900 shown of 2100.
	Object.defineProperty(car, 'scrollWidth', { value: 2100 });
	Object.defineProperty(car, 'clientWidth', { value: 900 });
	// At the start, back goes to the end.
	await fireEvent.click(screen.getByRole('button', { name: 'Previous charts' }));
	expect(scrollTo.mock.calls.at(-1)?.[0].left).toBe(1200);
	// At the end, next goes to the start.
	car.scrollLeft = 1200;
	await fireEvent.keyDown(car, { key: 'ArrowRight' });
	expect(scrollTo.mock.calls.at(-1)?.[0].left).toBe(0);
	// In between, both step by a card.
	car.scrollLeft = 600;
	await fireEvent.click(screen.getByRole('button', { name: 'Next charts' }));
	await fireEvent.keyDown(car, { key: 'ArrowLeft' });
	expect(scrollBy).toHaveBeenCalledTimes(2);
	expect(scrollTo).toHaveBeenCalledTimes(2);
});

test('the USD switch saves the choice and shows every amount in USD', async () => {
	const calls = core();
	render(CurrencySwitch, { place: '' });
	render(Dashboard);
	await screen.findByRole('button', { name: 'USD' });
	await fireEvent.click(screen.getByRole('button', { name: 'USD' }));
	await waitFor(() =>
		expect(screen.getByText(/Net worth today/).parentElement).toHaveTextContent('USD')
	);
	expect(calls.find((c) => c.cmd === 'set_dashboard_currency')?.args).toEqual({
		currency: 'USD'
	});
	expect(calls.filter((c) => c.cmd === 'dashboard_screen').at(-1)?.args).toEqual({
		range: 'all',
		trendsRange: 'all',
		displayCurrency: 'USD'
	});
	const text = document.body.textContent ?? '';
	expect(text).not.toMatch(/\d CAD/);
});

test('opens in the remembered currency', async () => {
	const calls = core({ dashboard_currency: 'USD' });
	render(CurrencySwitch, { place: '' });
	render(Dashboard);
	await screen.findByText(/Net worth today/);
	expect(calls.find((c) => c.cmd === 'dashboard_screen')?.args.displayCurrency).toBe('USD');
	expect(screen.getByRole('button', { name: 'USD' })).toHaveAttribute('aria-pressed', 'true');
});

test('shows a card for each trend, and the buttons and arrow keys scroll them', async () => {
	core();
	const scrollBy = vi.fn();
	Element.prototype.scrollBy = scrollBy;
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	expect(
		within(car)
			.getAllByRole('heading', { level: 3 })
			.map((h) => h.textContent)
	).toEqual([
		'Cash',
		'Total debt',
		'Change at each snapshot',
		'Year-over-year growth',
		'Assets and appreciation',
		'Allocation by class',
		'Allocation over time'
	]);
	expect(within(car).getByText(/1,000.00 CAD now/)).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Next charts' }));
	expect(scrollBy).toHaveBeenCalledTimes(1);
	await fireEvent.keyDown(car, { key: 'ArrowRight' });
	await fireEvent.keyDown(car, { key: 'ArrowLeft' });
	expect(scrollBy).toHaveBeenCalledTimes(3);
	expect(scrollBy.mock.calls[2][0].left).toBeLessThan(0);
});

test("shows each note once and net worth as unavailable when today's rate is missing", async () => {
	const note = 'No USD to CAD rate on or before 2026-12-20.';
	core({
		dashboard_screen: {
			...dashboardScreen,
			net_worth: null,
			composition: null,
			since_last_snapshot: null,
			missing_rates: ['USD to CAD'],
			notes: [note]
		}
	});
	render(Dashboard);
	await openNotes();
	expect(await screen.findAllByText(note)).toHaveLength(1);
	expect(screen.queryByText('USD to CAD')).not.toBeInTheDocument();
	expect(screen.getByText(/Net worth today/).parentElement).toHaveTextContent('Unavailable');
});

test('invites you to add accounts, or balances', async () => {
	core({ dashboard_screen: emptyDashboard });
	const view = render(Dashboard);
	expect(await screen.findByText('No accounts yet')).toBeInTheDocument();
	expect(screen.getByRole('link', { name: 'Add account' })).toHaveAttribute(
		'href',
		'/accounts/new'
	);
	view.unmount();

	core({ dashboard_screen: { ...emptyDashboard, has_accounts: true } });
	render(Dashboard);
	expect(await screen.findByText(/No history yet/)).toBeInTheDocument();
	expect(screen.getByRole('link', { name: /Add balances/ })).toHaveAttribute(
		'href',
		'/accounts'
	);
});

test('shows the message of a failed command', async () => {
	core({
		dashboard_screen: () => {
			throw { field: null, message: "can't open newt.db" };
		}
	});
	render(Dashboard);
	expect(await screen.findByRole('alert')).toHaveTextContent("can't open newt.db");
});

test('a snapshot recorded in the sidebar reloads the dashboard', async () => {
	let loads = 0;
	core({
		dashboard_screen: () => {
			loads++;
			return dashboardScreen;
		}
	});
	render(Dashboard);
	await waitFor(() => expect(loads).toBe(1));
	expect(screen.queryByRole('button', { name: /Record snapshot/ })).toBeNull();
	dataChanged();
	await waitFor(() => expect(loads).toBe(2));
});

test("the new cards show the core's summaries, the pie note and a table for each", async () => {
	core();
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	expect(within(car).getByText('12.3% over the year before the last snapshot')).toBeInTheDocument();
	expect(within(car).getByText('Worth 450,000.00 CAD now.')).toBeInTheDocument();
	expect(within(car).getByText(/Not shown \(debts exceed assets\): Equities/)).toBeInTheDocument();
	expect(within(car).getByText(/Largest at the last snapshot, 2026-12-01/)).toBeInTheDocument();
	// The pie's slices and the columns are also listed as tables.
	expect(within(car).getAllByText('Unclassified').length).toBeGreaterThan(0);
	expect(within(car).getAllByText('Show as a table')).toHaveLength(4);
	for (const label of [
		'Year-over-year growth at each snapshot',
		'Cost basis and appreciation over time',
		'Allocation by asset class today',
		'Allocation by asset class at each snapshot'
	]) {
		expect(within(car).getByRole('img', { name: label })).toBeInTheDocument();
	}
});

test('the pie card says what it shows when no class is left out', async () => {
	const pie = dashboardScreen.extra_charts.allocation_pie!;
	core({
		dashboard_screen: {
			...dashboardScreen,
			extra_charts: {
				...dashboardScreen.extra_charts,
				allocation_pie: { ...pie, excluded: null }
			}
		}
	});
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	expect(within(car).getByText('Today, by top-level asset class')).toBeInTheDocument();
});

test('a missing rate today shows the note on the pie card and no pie', async () => {
	const base = dashboardScreen;
	core({
		dashboard_screen: {
			...base,
			extra_charts: {
				...base.extra_charts,
				allocation_pie: {
					...base.extra_charts.allocation_pie!,
					slices: [],
					excluded: null,
					missing_rate: 'No USD to CAD rate on or before 2026-12-20.'
				}
			}
		}
	});
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	expect(within(car).getByText('No USD to CAD rate on or before 2026-12-20.')).toBeInTheDocument();
	expect(within(car).queryByRole('img', { name: 'Allocation by asset class today' })).toBeNull();
	// The other cards are unaffected.
	expect(within(car).getByRole('img', { name: 'Cash over time' })).toBeInTheDocument();
});

test('Choose charts lists every card, marks those without data and saves each tick', async () => {
	const hidden: string[][] = [];
	const base = dashboardScreen;
	core({
		set_dashboard_hidden_charts: (args: Record<string, unknown>) => {
			hidden.push(args.hidden as string[]);
			return null;
		},
		dashboard_screen: {
			...base,
			chart_choices: base.chart_choices.map((c) =>
				c.key === 'yoy' ? { ...c, has_data: false } : c
			)
		}
	});
	render(Dashboard);
	await fireEvent.click(await screen.findByRole('button', { name: 'Choose charts' }));
	const panel = screen.getByRole('dialog', { name: 'Choose charts' });
	expect(within(panel).getAllByRole('checkbox')).toHaveLength(7);
	expect(within(panel).getByText('No data yet')).toBeInTheDocument();
	await fireEvent.click(within(panel).getByRole('checkbox', { name: /^Total debt/ }));
	await waitFor(() => expect(hidden).toEqual([['debt']]));
	// Done closes the panel.
	await fireEvent.click(within(panel).getByRole('button', { name: 'Done' }));
	expect(screen.queryByRole('dialog')).toBeNull();
});

test('hiding every card says so and keeps the button', async () => {
	const base = dashboardScreen;
	core({
		dashboard_screen: {
			...base,
			trends: [],
			extra_charts: {
				yoy: null,
				appreciation: null,
				allocation_pie: null,
				allocation_time: null
			},
			chart_choices: base.chart_choices.map((c) => ({ ...c, shown: false }))
		}
	});
	render(Dashboard);
	expect(await screen.findByText('No charts chosen.')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Choose charts' })).toBeInTheDocument();
	expect(screen.queryByLabelText('Trend charts')).toBeNull();
});

test('quick ticks keep each other, and a failed save puts the box back', async () => {
	const saved: string[][] = [];
	let fail = false;
	core({
		set_dashboard_hidden_charts: (args: Record<string, unknown>) => {
			if (fail) throw { field: null, message: 'Could not save.' };
			saved.push(args.hidden as string[]);
			return null;
		}
	});
	render(Dashboard);
	await fireEvent.click(await screen.findByRole('button', { name: 'Choose charts' }));
	const panel = screen.getByRole('dialog', { name: 'Choose charts' });
	// Two ticks before the first save has finished.
	await fireEvent.click(within(panel).getByRole('checkbox', { name: /^Total debt/ }));
	await fireEvent.click(within(panel).getByRole('checkbox', { name: /^Cash/ }));
	await waitFor(() => expect(saved).toHaveLength(2));
	expect(saved[1].sort()).toEqual(['debt', 'type:cash']);
	// A failed save shows the error and leaves the box as the screen has it.
	fail = true;
	const yoy = within(panel).getByRole('checkbox', { name: /^Year-over-year/ });
	await fireEvent.click(yoy);
	expect(await screen.findByRole('alert')).toHaveTextContent('Could not save.');
	await waitFor(() => expect(yoy).toBeChecked());
});

test('Escape closes the chooser and ticking a card back on saves it', async () => {
	const saved: string[][] = [];
	const base = dashboardScreen;
	core({
		set_dashboard_hidden_charts: (args: Record<string, unknown>) => {
			saved.push(args.hidden as string[]);
			return null;
		},
		dashboard_screen: {
			...base,
			chart_choices: base.chart_choices.map((c) => (c.key === 'debt' ? { ...c, shown: false } : c))
		}
	});
	render(Dashboard);
	const open = await screen.findByRole('button', { name: 'Choose charts' });
	await fireEvent.click(open);
	const panel = screen.getByRole('dialog', { name: 'Choose charts' });
	await fireEvent.click(within(panel).getByRole('checkbox', { name: /^Total debt/ }));
	await waitFor(() => expect(saved).toEqual([[]]));
	await fireEvent.keyDown(panel, { key: 'Escape' });
	expect(screen.queryByRole('dialog')).toBeNull();
	expect(open).toHaveFocus();
});

test('a card without data is not in the carousel, and the message says so when none is left', async () => {
	const base = dashboardScreen;
	core({
		dashboard_screen: {
			...base,
			trends: [],
			extra_charts: { yoy: null, appreciation: null, allocation_pie: null, allocation_time: null },
			chart_choices: base.chart_choices.map((c, i) => ({ ...c, shown: i === 0, has_data: false }))
		}
	});
	render(Dashboard);
	expect(await screen.findByText('None of the chosen charts has data yet.')).toBeInTheDocument();
	expect(screen.queryByLabelText('Trend charts')).toBeNull();
});

test('the CAD / USD switch changes the new cards', async () => {
	core();
	render(CurrencySwitch, { place: '' });
	render(Dashboard);
	const car = await screen.findByLabelText('Trend charts');
	expect(within(car).getByText('Worth 450,000.00 CAD now.')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'USD' }));
	await waitFor(() =>
		expect(
			within(screen.getByLabelText('Trend charts')).getByText('Worth 450,000.00 USD now.')
		).toBeInTheDocument()
	);
	expect(
		within(screen.getByLabelText('Trend charts')).getByText(/\(-12,000.00 USD\)/)
	).toBeInTheDocument();
});

test('a chart and its title lead to the same chart on the Charts screen', async () => {
	core();
	render(Dashboard);
	const cards = await screen.findByRole('group', { name: 'Trend charts' });
	expect(within(cards).getByRole('link', { name: 'Year-over-year growth' })).toHaveAttribute(
		'href',
		'/charts?chart=yoy&range=all'
	);
	vi.mocked(goto).mockClear();
	await fireEvent.click(within(cards).getByRole('img', { name: 'Allocation by asset class today' }));
	expect(goto).toHaveBeenLastCalledWith('/charts?chart=allocation-pie&range=all');
	await fireEvent.click(screen.getByRole('img', { name: 'Net worth over time, stacked by type' }));
	expect(goto).toHaveBeenLastCalledWith('/charts?chart=net-worth&range=all');
	// Opening a card's table stays on the dashboard.
	vi.mocked(goto).mockClear();
	await fireEvent.click(within(cards).getAllByText('Show as a table')[0]);
	expect(goto).not.toHaveBeenCalled();
});

test('a type gone before the range does not shift the table columns', async () => {
	const ranged = dashboardScreen.chart!;
	const gone = { name: 'Gone', category: 'asset' };
	const all = {
		...ranged,
		types: [gone, ...ranged.types],
		points: ranged.points.map((p) => ({ ...p, by_type: [p.net_worth, ...p.by_type] }))
	};
	fakeCore({
		dashboard_currency: () => 'CAD',
		dashboard_screen: (args: unknown) => {
			const { range } = args as { range: string };
			return { ...dashboardScreen, range, chart: range === 'all' ? all : ranged };
		}
	});
	render(Dashboard);
	const ranges = await screen.findByRole('group', { name: 'Time range' });
	await fireEvent.click(within(ranges).getByRole('button', { name: '1Y' }));
	await waitFor(() =>
		expect(screen.queryByRole('columnheader', { name: 'Gone' })).not.toBeInTheDocument()
	);
});

test('the Untaxed card shows the core figures and lists the accounts', async () => {
	const a = (text: string) => ({ amount: text, currency: 'CAD', text });
	const row = (id: string, name: string, kind: string, text: string) => ({
		account_id: id,
		account_name: name,
		kind,
		amount: a(text)
	});
	core({
		dashboard_screen: () => ({
			...dashboardScreen,
			untaxed: {
				total: a('1,500.00'),
				net_worth: a('5,000.00'),
				share: '30%',
				pre_tax: a('1,000.00'),
				gains: a('500.00'),
				rows: [row('a1', 'Example Retirement', 'pre_tax', '1,000.00')],
				unknown: [row('a2', 'Example Broker', 'unknown', '250.00')],
				note: 'Cost missing for 1 account.'
			}
		})
	});
	render(Dashboard);
	const card = await screen.findByRole('region', { name: 'Untaxed' });
	expect(card).toHaveTextContent('of net worth 5,000.00 (30%)');
	expect(card).toHaveTextContent('Cost missing for 1 account.');
	await fireEvent.click(within(card).getByRole('button', { name: 'Details…' }));
	expect(within(card).getByRole('link', { name: 'Example Broker' })).toHaveAttribute(
		'href',
		'/accounts/a2'
	);
});
