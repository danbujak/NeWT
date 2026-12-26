import { render, screen } from '@testing-library/svelte';
import { expect, test, vi } from 'vitest';
import IncomeCharts from './IncomeCharts.svelte';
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
	net: null,
	take_home: null,
	savings_growth: null,
	investment_growth: null,
	...over
});
const years = [
	year({ year: 2030, gross: money('100000', '100,000') }),
	year({ year: 2031, so_far: true, investment_growth: money('-500', '-500') })
];

test('shows the tiles and only the charts that have figures', () => {
	const tiles = [{ label: 'Investment growth', value: money('-500', '-500') }];
	render(IncomeCharts, { charts: { tile_year: 2030, tiles, years: [years[0]] } });
	expect(screen.getByRole('group', { name: 'Investment growth' })).toHaveTextContent(
		'Investment growth, 2030 -$500'
	);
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
