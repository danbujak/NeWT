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
	savings_share: null,
	investment_share: null,
	...over
});
const years = [
	year({ year: 2030, gross: money('100000', '100,000') }),
	year({ year: 2031, so_far: true, investment_growth: money('-500', '-500') })
];

test('summarises the picked entry, with a dash for a figure it lacks', () => {
	const entry = (id: string, name: string) => ({
		id,
		name,
		year: 2030,
		gross: null,
		take_home: null,
		savings_growth: null,
		investment_growth: money('-500', '-500')
	});
	render(IncomeSummary, {
		entries: [entry('y', '2030'), entry('q', 'Made-up trip')],
		picked: 'q',
		onpick: () => {}
	});
	const card = screen.getByRole('region', { name: 'Summary' });
	expect(card).toHaveTextContent('Investment growth -$500');
	expect(card).toHaveTextContent('Gross income —');
	expect(screen.getAllByRole('option').map((o) => o.textContent)).toEqual([
		'2030',
		'Made-up trip'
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
