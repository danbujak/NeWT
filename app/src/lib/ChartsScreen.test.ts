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
		onClick: () => {}
	})
}));

import Charts from './Charts.svelte';

afterEach(() => clearMocks());

function core() {
	return fakeCore({
		dashboard_currency: () => 'CAD',
		charts_screen: () => dashboardScreen,
		projection_screen: () => ({
			input: { target: '', saving: '', growth: '', birth_year: '' },
			display_currency: 'CAD',
			today_value: null,
			reach_saving: null,
			reach_coast: null,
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

test('a link sets the range, and the switch asks the core again', async () => {
	const calls = core();
	render(Charts, { goto: vi.fn(), show: 'yoy', showRange: '3y' });
	const range = await screen.findByRole('group', { name: 'Trends time range' });
	const asked = () => calls.filter((c) => c.cmd === 'charts_screen').at(-1)?.args;
	expect(asked()).toEqual({ range: 'all', trendsRange: '3y', displayCurrency: 'CAD' });
	await fireEvent.click(within(range).getByRole('button', { name: '1Y' }));
	await waitFor(() => expect(asked()?.trendsRange).toBe('1y'));
});

test('allocation over time says when a date is estimated', async () => {
	const extra = dashboardScreen.extra_charts;
	const [first, last] = extra.allocation_time!.columns;
	fakeCore({
		dashboard_currency: () => 'CAD',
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
