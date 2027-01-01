import { setTypeColours } from './api.ts';
import { expect, test } from 'vitest';
import {
	accountOption,
	appreciationOption,
	classColor,
	classHistoryOption,
	classPieOption,
	compactTick,
	compositionOption,
	moneyFlowOption,
	netWorthOption,
	projectionOption,
	trendOption,
	yoyOption
} from './charts.ts';
import { dashboardScreen, propertyChart } from './testing.ts';

setTypeColours([
	{ name: 'Cash', colour: 0 },
	{ name: 'Property', colour: 2 },
	{ name: 'Mortgage', colour: 5 }
]);

// A fake resolver that returns the variable name, so tests can see which
// colour was asked for.
const resolve = (v: string) => (v.startsWith('var(') ? v.slice(4, -1) : v);

type Series = {
	name?: string;
	type: string;
	stack?: string;
	color?: string;
	data: unknown[];
};
const seriesOf = (o: unknown) => (o as { series: Series[] }).series;

test('the net worth chart stacks one series per type and ends with a net worth line', () => {
	const series = seriesOf(netWorthOption(dashboardScreen.chart, resolve));
	expect(series.map((s) => s.name)).toEqual(['Cash', 'Property', 'Mortgage', 'Net worth']);
	expect(series.slice(0, 3).every((s) => s.stack === 'types')).toBe(true);
	expect(series[3].stack).toBeUndefined();
	expect(series.map((s) => s.color)).toEqual(['--s-type-1', '--s-type-3', '--s-type-6', '--ink']);
	// Values are the core's exact strings.
	expect(series[2].data[0]).toEqual(['2025-12-01', '-151000.00']);
	expect(series[3].data[1]).toEqual(['2026-12-01', '301000.00']);
});

test('the net worth chart can leave out its hover popup', () => {
	const shown = (on?: boolean) =>
		(netWorthOption(dashboardScreen.chart, resolve, on) as { tooltip: { showContent: boolean } })
			.tooltip.showContent;
	expect(shown()).toBe(true);
	expect(shown(false)).toBe(false);
});

test('the ring has the positive asset types and the total in the middle', () => {
	const o = compositionOption(dashboardScreen.composition!, resolve) as {
		series: { type: string; data: { name: string; value: string }[] }[];
		graphic: { style: { text: string } };
	};
	expect(o.series[0].type).toBe('pie');
	expect(o.series[0].data).toEqual([
		{ name: 'Cash', value: '1000.00', itemStyle: { color: '--s-type-1' } },
		{ name: 'Property', value: '450000.00', itemStyle: { color: '--s-type-3' } }
	]);
	expect(o.graphic.style.text).toBe('Net worth\n301,000.00');
});

test('trend lines take their type colour, and total debt the debt colour', () => {
	const [cash, debt, bars] = dashboardScreen.trends;
	expect(seriesOf(trendOption(cash, resolve))[0].color).toBe('--s-type-1');
	expect(seriesOf(trendOption(debt, resolve))[0].color).toBe('--s-debt');
	expect(seriesOf(trendOption(cash, resolve))[0].data[0]).toEqual(['2025-12-01', '1000.00']);
	const bar = seriesOf(trendOption(bars, resolve))[0];
	expect(bar.type).toBe('bar');
});

test('snapshot bars are green for up and red for down', () => {
	const bars = {
		...dashboardScreen.trends[2],
		points: [
			{
				date: '2026-03-01',
				value: { amount: '10', currency: 'CAD', text: '+10.00' },
				since: null
			},
			{
				date: '2026-06-01',
				value: { amount: '-5', currency: 'CAD', text: '-5.00' },
				since: null
			}
		]
	};
	const data = seriesOf(trendOption(bars, resolve))[0].data as {
		itemStyle: { color: string };
	}[];
	expect(data.map((d) => d.itemStyle.color)).toEqual(['--up', '--down']);
});

test('the account chart has a value line and, with book value, a dashed one', () => {
	const series = seriesOf(accountOption(propertyChart, resolve));
	expect(series.map((s) => s.name)).toEqual(['Value', 'Cost basis']);
	expect((series[1] as unknown as { lineStyle: { type: string } }).lineStyle.type).toBe('dashed');
	expect(series[0].color).toBe('--s-inv');
	expect(series[0].data[0]).toEqual(['2025-01-01', '500000.00']);
	const owed = seriesOf(
		accountOption({ ...propertyChart, owed: true, has_book_value: false }, resolve)
	);
	expect(owed.map((s) => s.name)).toEqual(['Owed']);
	expect(owed[0].color).toBe('--s-debt');
});

test('compact ticks', () => {
	expect(compactTick(1_200_000)).toBe('1.2M');
	expect(compactTick(250_000)).toBe('250k');
	expect(compactTick(0)).toBe('0');
	expect(compactTick(-50_000)).toBe('-50k');
	expect(compactTick(500)).toBe('500');
});

const extra = dashboardScreen.extra_charts;

test("yearly growth bars are red below zero and green otherwise, with the core's percentages", () => {
	const o = yoyOption(extra.yoy!, resolve) as unknown as {
		series: {
			data: { value: [string, string]; itemStyle: { color: string } }[];
		}[];
	};
	const bars = o.series[0].data;
	expect(bars.map((b) => b.value)).toEqual([
		['2025-12-01', '-4.0'],
		['2026-12-01', '12.3']
	]);
	expect(bars.map((b) => b.itemStyle.color)).toEqual(['--down', '--up']);
});

test('assets and appreciation stack book value under appreciation', () => {
	const o = appreciationOption(extra.appreciation!, resolve) as unknown as {
		series: { name: string; stack: string; data: [string, string][] }[];
	};
	expect(o.series.map((s) => s.name)).toEqual(['Cost basis', 'Appreciation']);
	expect(o.series.every((s) => s.stack === 'worth')).toBe(true);
	expect(o.series[1].data[1]).toEqual([
		'2026-12-01',
		extra.appreciation!.points[1].appreciation.amount
	]);
});

test('the class pie uses the class colours, grey for Unclassified, and the total inside', () => {
	const o = classPieOption(extra.allocation_pie!, resolve) as unknown as {
		series: { data: { name: string; itemStyle: { color: string } }[] }[];
		graphic: { style: { text: string } };
	};
	expect(o.series[0].data.map((d) => d.itemStyle.color)).toEqual([classColor(1), classColor(null)]);
	expect(classColor(null)).not.toBe(classColor(0));
	expect(o.graphic.style.text).toContain('451,000.00');
});

test('allocation over time stacks one bar series per class in the same colours as the pie', () => {
	const o = classHistoryOption(extra.allocation_time!, resolve) as unknown as {
		series: { name: string; stack: string; data: string[]; color: string }[];
		xAxis: { data: string[] };
	};
	expect(o.xAxis.data).toEqual(['2025-12-01', '2026-12-01']);
	expect(o.series.map((s) => s.name)).toEqual(['Real estate', 'Unclassified']);
	expect(o.series[0].data).toEqual(['0.99', '0.9978']);
	expect(o.series.map((s) => s.color)).toEqual([classColor(1), classColor(null)]);
});

test('the class palette repeats rather than running out', () => {
	expect(classColor(9)).toBe(classColor(1));
});

test('an estimated date reads with ≈ in the hover details', () => {
	const [first, last] = extra.allocation_time!.columns;
	const o = classHistoryOption(
		{ ...extra.allocation_time!, columns: [{ ...first, estimated: true }, last] },
		resolve
	) as unknown as { tooltip: { formatter: (p: unknown) => string } };
	expect(o.tooltip.formatter([{ dataIndex: 0 }])).toContain(`<b>≈ ${first.date}</b>`);
	expect(o.tooltip.formatter([{ dataIndex: 1 }])).toContain(`<b>${last.date}</b>`);
});

test('the projection time axis shows the age under each year', () => {
	const chart = {
		from: '2025-01-01',
		to: '2031-01-01',
		legend: [],
		actual: [],
		trend: [],
		saving: [],
		coast: [],
		goals: [],
		series: [],
		target_above: false
	};
	type Axis = { axisLabel?: { formatter: (value: number) => string } };
	const axis = (birth_year: number | null) =>
		projectionOption({ ...chart, birth_year }, resolve).xAxis as Axis;
	const label = axis(1990).axisLabel!.formatter;
	expect(label(new Date(2031, 0, 1).getTime())).toBe('{year|2031}\nage 41');
	expect(label(new Date(2031, 6, 1).getTime())).toBe('Jul');
	expect(label(new Date(2031, 6, 15).getTime())).toBe('15');
	expect(axis(null).axisLabel).toBeUndefined();
});

test('a money-flow diagram writes amounts, shares or names alone', () => {
	const diagram = {
		boxes: [
			{ id: 'a', name: 'Salary', column: 0, tone: 'source', value: '100', text: '100', percent: '100%' },
			{ id: 'income', name: 'Income', column: 1, tone: 'source', value: '100', text: '100', percent: '100%' }
		],
		bands: [
			{ from: 'a', to: 'income', tone: 'source', value: '100', text: '100', percent: '100%' }
		]
	};
	type Box = { formatter: (p: unknown) => string };
	const written = (show: 'amounts' | 'percent' | 'hidden') => {
		const option = moneyFlowOption(diagram, resolve, show) as unknown as {
			tooltip: Box;
			series: { label: Box; links: { figure: string }[] };
		};
		const link = option.series.links[0];
		return [
			option.series.label.formatter({ name: 'a' }),
			option.tooltip.formatter({
				dataType: 'edge',
				data: { source: 'a', target: 'income', figure: link.figure }
			})
		];
	};
	expect(written('amounts')).toEqual(['Salary {v|$100}', 'Salary to Income $100']);
	expect(written('percent')).toEqual(['Salary {v|100%}', 'Salary to Income 100%']);
	expect(written('hidden')).toEqual(['Salary', 'Salary to Income']);
});
