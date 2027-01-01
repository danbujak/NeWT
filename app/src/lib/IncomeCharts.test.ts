import { render, screen } from '@testing-library/svelte';
import { expect, test, vi } from 'vitest';
import IncomeCharts from './IncomeCharts.svelte';
import IncomeSummary from './IncomeSummary.svelte';
import { growthSourceOption, incomeByYearOption } from './charts.ts';
import type { IncomeChartYear } from './bindings.ts';

vi.mock('./echarts.ts', () => ({
	createChart: () => ({ setOption() {}, resize() {}, dispose() {}, onClick() {}, onZoom() {} })
}));

const money = (amount: string, text: string) => ({ amount, text, currency: 'CAD' });
const year = (over: Partial<IncomeChartYear>): IncomeChartYear => ({
	year: 2030,
	so_far: false,
	gross: null,
	salary: null,
	net: null,
	take_home: null,
	capital_gains: null,
	savings_growth: null,
	investment_growth: null,
	...over
});
const years = [
	year({ year: 2030, gross: money('100000', '100,000') }),
	year({ year: 2031, so_far: true, investment_growth: money('-500', '-500') })
];

test('summarises the picked year, with a dash for a figure it lacks', () => {
	const two = [
		year({ year: 2030, investment_growth: money('-500', '-500') }),
		year({ year: 2031, so_far: true, gross: money('2000', '2,000') })
	];
	render(IncomeSummary, {
		screen: {
			currency: 'CAD',
			columns: [{ year: 2031, so_far: true, typed: false, form: null as never, section: 'y' }],
			rows: [],
			charts: { summary_year: 2030, years: two },
			entries: [
				{ id: 'q', name: '2031-Q1', year: 2031 },
				{ id: 'y', name: '2031', year: 2031 }
			],
			note: null
		},
		picked: 'y:2030',
		onpick: () => {}
	});
	const card = screen.getByRole('region', { name: 'Year summary' });
	expect(card).toHaveTextContent('Investment growth -$500');
	expect(card).toHaveTextContent('Gross income —');
	// A year is one choice; another of its entries follows by name.
	expect(screen.getAllByRole('option').map((o) => o.textContent?.trim())).toEqual([
		'2031 so far',
		'2031-Q1',
		'2030'
	]);
});

test('leaves out a chart with no figures', () => {
	render(IncomeCharts, { charts: { summary_year: 2030, years: [years[0]] } });
	expect(screen.getByRole('region', { name: 'Income by year' })).toBeInTheDocument();
	expect(screen.queryByRole('region', { name: 'Where net worth growth came from' })).toBeNull();
});

test('passes the exact amounts to the chart, with gaps for blank ones', () => {
	type Option = {
		xAxis: { data: string[]; axisLabel: { showMaxLabel: boolean } };
		series: { data: (string | null)[]; stack?: string }[];
	};
	const lines = incomeByYearOption(years, () => 'red') as unknown as Option;
	expect(lines.xAxis.data).toEqual(['2030', '2031 so far']);
	expect(lines.xAxis.axisLabel.showMaxLabel).toBe(true);
	expect(lines.series[0].data).toEqual(['100000', null]);

	const bars = growthSourceOption(years, () => 'red') as unknown as Option;
	expect(bars.series.map((s) => s.stack)).toEqual(['growth', 'growth']);
	expect(bars.series[1].data).toEqual([null, '-500']);
});
