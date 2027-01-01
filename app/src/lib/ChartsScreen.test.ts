import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import { dashboardScreen, fakeCore } from './testing.ts';

// Replace ECharts so jsdom never runs it.
vi.mock('./echarts.ts', () => ({
	createChart: () => ({
		setOption: () => {},
		resize: () => {},
		dispose: () => {},
		onClick: () => {},
		onZoom: () => {},
		getZoom: () => null,
		setZoom: () => {}
	})
}));

import Charts from './Charts.svelte';

afterEach(() => {
	clearMocks();
	localStorage.clear();
});

function core() {
	return fakeCore({
		dashboard_currency: () => 'CAD',
		income_screen: () => ({ currency: 'CAD', columns: [], rows: [], charts: { years: [] } }),
		charts_screen: () => dashboardScreen,
		projection_screen: () => ({
			input: { target: '', saving: '', growth: '', birth_year: '' },
			display_currency: 'CAD',
			today_value: null,
			reach_saving: null,
			reach_coast: null,
			reach_trend: null,
			note: null,
			chart: null
		})
	});
}

test('every dashboard chart is here at full size', async () => {
	core();
	render(Charts, { goto: vi.fn() });
	for (const t of dashboardScreen.trends) {
		expect(await screen.findByRole('heading', { name: t.title })).toBeInTheDocument();
	}
	for (const name of ['Net worth over time', 'Year-over-year growth', 'Allocation by class']) {
		expect(screen.getByRole('heading', { name })).toBeInTheDocument();
	}
	expect(screen.getByRole('img', { name: 'Allocation by asset class today' })).toHaveStyle({
		height: '420px'
	});
});

test('a link sets the range of its card only, and its switch asks the core again', async () => {
	const calls = core();
	render(Charts, { goto: vi.fn(), show: 'yoy', showRange: '3y' });
	const range = await screen.findByRole('group', { name: 'Year-over-year growth time range' });
	const other = screen.getByRole('group', { name: 'Allocation over time time range' });
	expect(within(range).getByRole('button', { name: '3Y' })).toHaveAttribute('aria-pressed', 'true');
	expect(within(other).getByRole('button', { name: 'All' })).toHaveAttribute('aria-pressed', 'true');
	// The pie is today only.
	expect(
		screen.queryByRole('group', { name: 'Allocation by class time range' })
	).not.toBeInTheDocument();
	const asked = () => calls.filter((c) => c.cmd === 'charts_screen').at(-1)?.args;
	expect(asked()).toEqual({ range: '3y', trendsRange: '3y', displayCurrency: 'CAD' });
	await fireEvent.click(within(range).getByRole('button', { name: '1Y' }));
	await waitFor(() => expect(asked()?.trendsRange).toBe('1y'));
});

test('a card with nothing in its range stays, so it can be switched back', async () => {
	fakeCore({
		dashboard_currency: () => 'CAD',
		income_screen: () => ({ currency: 'CAD', columns: [], rows: [], charts: { years: [] } }),
		charts_screen: (args: unknown) => {
			const { trendsRange } = args as { trendsRange: string };
			return trendsRange === 'all'
				? dashboardScreen
				: { ...dashboardScreen, extra_charts: { ...dashboardScreen.extra_charts, yoy: null } };
		},
		projection_screen: () => ({
			input: { target: '', saving: '', growth: '', birth_year: '' },
			display_currency: 'CAD',
			today_value: null,
			reach_saving: null,
			reach_coast: null,
			reach_trend: null,
			note: null,
			chart: null
		})
	});
	render(Charts, { goto: vi.fn() });
	const name = 'Year-over-year growth time range';
	const range = await screen.findByRole('group', { name });
	await fireEvent.click(within(range).getByRole('button', { name: '1Y' }));
	expect(await screen.findByText('Nothing in this range.')).toBeInTheDocument();
	await fireEvent.click(
		within(screen.getByRole('group', { name })).getByRole('button', { name: 'All' })
	);
	await waitFor(() =>
		expect(screen.queryByText('Nothing in this range.')).not.toBeInTheDocument()
	);
});

test('a card keeps its drawing while a new range is on the way, or fails', async () => {
	fakeCore({
		dashboard_currency: () => 'CAD',
		income_screen: () => ({ currency: 'CAD', columns: [], rows: [], charts: { years: [] } }),
		charts_screen: (args: unknown) => {
			const { trendsRange } = args as { trendsRange: string };
			if (trendsRange === '1y') throw { kind: 'db', message: 'Could not read' };
			return trendsRange === 'all'
				? dashboardScreen
				: { ...dashboardScreen, extra_charts: { ...dashboardScreen.extra_charts, yoy: null } };
		},
		projection_screen: () => ({
			input: { target: '', saving: '', growth: '', birth_year: '' },
			display_currency: 'CAD',
			today_value: null,
			reach_saving: null,
			reach_coast: null,
			reach_trend: null,
			note: null,
			chart: null
		})
	});
	render(Charts, { goto: vi.fn() });
	const name = 'Year-over-year growth time range';
	const pick = async (label: string) =>
		fireEvent.click(
			within(await screen.findByRole('group', { name })).getByRole('button', { name: label })
		);
	await pick('3Y');
	expect(await screen.findByText('Nothing in this range.')).toBeInTheDocument();
	await pick('1Y');
	expect(await screen.findByRole('alert')).toBeInTheDocument();
	expect(screen.getByText('Nothing in this range.')).toBeInTheDocument();
});

test('allocation over time says when a date is estimated', async () => {
	const extra = dashboardScreen.extra_charts;
	const [first, last] = extra.allocation_time!.columns;
	fakeCore({
		dashboard_currency: () => 'CAD',
		income_screen: () => ({ currency: 'CAD', columns: [], rows: [], charts: { years: [] } }),
		charts_screen: () => ({
			...dashboardScreen,
			extra_charts: {
				...extra,
				allocation_time: {
					...extra.allocation_time!,
					columns: [{ ...first, estimated: true }, last]
				}
			}
		}),
		projection_screen: () => ({
			input: { target: '', saving: '', growth: '', birth_year: '' },
			display_currency: 'CAD',
			today_value: null,
			reach_saving: null,
			reach_coast: null,
			reach_trend: null,
			note: null,
			chart: null
		})
	});
	render(Charts, { goto: vi.fn() });
	expect(await screen.findByText('≈ Estimate')).toBeInTheDocument();
	const card = within(document.querySelector<HTMLElement>('[data-chart="allocation-time"]')!);
	expect(card.getByRole('cell', { name: `≈ ${first.date}` })).toBeInTheDocument();
	expect(card.getByRole('cell', { name: last.date })).toBeInTheDocument();
});

test('a section closes, stays closed, and opens for a link into it', async () => {
	core();
	const first = render(Charts, { goto: vi.fn() });
	const trends = await screen.findByRole('button', { name: 'Trends' });
	const card = screen.getByRole('heading', { name: 'Year-over-year growth' });
	await fireEvent.click(trends);
	expect(trends).toHaveAttribute('aria-expanded', 'false');
	expect(card).not.toBeVisible();
	first.unmount();

	const second = render(Charts, { goto: vi.fn() });
	expect(await screen.findByRole('button', { name: 'Trends' })).toHaveAttribute(
		'aria-expanded',
		'false'
	);
	second.unmount();

	render(Charts, { goto: vi.fn(), show: 'yoy' });
	expect(await screen.findByRole('button', { name: 'Trends' })).toHaveAttribute(
		'aria-expanded',
		'true'
	);
	// Closing another section keeps what is remembered about the linked one.
	await fireEvent.click(screen.getByRole('button', { name: 'Projection' }));
	expect(JSON.parse(localStorage.getItem('charts-closed')!)).toEqual(['trends', 'projection']);
});
