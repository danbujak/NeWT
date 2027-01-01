import { fireEvent, render, screen } from '@testing-library/svelte';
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
	salary: null,
	net: null,
	take_home: null,
	capital_gains: null,
	savings_growth: null,
	investment_growth: null,
	savings_share: null,
	investment_share: null,
	...over
});
const years = [
	year({ year: 2030, gross: money('100000', '100,000') }),
	year({ year: 2031, so_far: true, investment_growth: money('-500', '-500') })
];

test('summarises the chosen year and shows only the charts that have figures', async () => {
	const two = [
		year({ year: 2030, investment_growth: money('-500', '-500') }),
		year({ year: 2031, so_far: true, gross: money('2000', '2,000') })
	];
	render(IncomeCharts, { charts: { summary_year: 2030, years: two } });
	const card = screen.getByRole('region', { name: 'Year summary' });
	expect(card).toHaveTextContent('Investment growth -$500');
	expect(card).toHaveTextContent('Gross income —');
	await fireEvent.change(screen.getByLabelText('Summary year'), { target: { value: '2031' } });
	expect(card).toHaveTextContent('Gross income $2,000');
	expect(card).toHaveTextContent('Investment growth —');
	expect(screen.getByRole('option', { name: '2031 so far' })).toBeInTheDocument();
	expect(screen.getByRole('region', { name: 'Where net worth growth came from' })).toBeInTheDocument();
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

test('writes a share only in a part tall enough to hold it', () => {
	type Bars = { series: { label: { formatter: (p: { dataIndex: number }) => string } }[] };
	const split = year({
		savings_growth: money('99000', '99,000'),
		investment_growth: money('1000', '1,000'),
		savings_share: '99%',
		investment_share: '1%'
	});
	const bars = growthSourceOption([split], () => 'red', true) as unknown as Bars;
	expect(bars.series.map((s) => s.label.formatter({ dataIndex: 0 }))).toEqual(['99%', '']);
});
