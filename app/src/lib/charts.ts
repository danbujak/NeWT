// Turns the core's chart data into ECharts options. These functions map
// fields and pick colours; they do no arithmetic on amounts. Values go to
// ECharts as the core's exact decimal strings, and every number a person
// reads (tooltips) is the core's own text. Stacking is ECharts' job. The
// retirement chart alone compares and subtracts amounts, to place its band and
// axis; none of that is ever shown as a figure.

import type {
	AccountChart,
	AppreciationChart,
	ClassHistory,
	ClassPie,
	Composition,
	IncomeChartYear,
	IncomeDiagram,
	NetWorthChart,
	ProjectionChart,
	SimulationRun,
	Trend,
	TrendPoint,
	YoyChart
} from './bindings.ts';
import type { EChartsOption } from './echarts.ts';
import { typeColor } from './api.ts';

export type Resolve = (cssVar: string) => string;

/** Escapes text going into a tooltip, which ECharts shows as HTML. */
export function esc(text: string): string {
	return text
		.replace(/&/g, '&amp;')
		.replace(/</g, '&lt;')
		.replace(/>/g, '&gt;')
		.replace(/"/g, '&quot;');
}

/**
 * Axis tick labels only: 1.2M, 250k, 0, -50k. This formats the tick
 * positions ECharts chose, never an amount that is stored or shown as a
 * figure.
 */
export function compactTick(value: number): string {
	const abs = Math.abs(value);
	const trim = (n: number) => String(Math.round(n * 10) / 10);
	if (abs >= 1_000_000) return `${trim(value / 1_000_000)}M`;
	if (abs >= 1_000) return `${trim(value / 1_000)}k`;
	return String(value);
}

const axes = (ticks?: number) => ({
	grid: { left: 8, right: 16, top: 12, bottom: 8, containLabel: true },
	xAxis: { type: 'time' as const },
	yAxis: {
		type: 'value' as const,
		splitNumber: ticks,
		axisLabel: { formatter: compactTick }
	}
});

export function netWorthOption(
	chart: NetWorthChart,
	resolve: Resolve,
	hoverValues = true
): EChartsOption {
	const stacks = chart.types.map((type, i) => ({
		name: type.name,
		type: 'line',
		stack: 'types',
		areaStyle: { opacity: 0.85 },
		showSymbol: false,
		lineStyle: { width: 0 },
		itemStyle: { color: resolve(typeColor(type.name)) },
		color: resolve(typeColor(type.name)),
		data: chart.points.map((p) => [p.date, p.by_type[i].amount])
	}));
	const ink = resolve('--ink');
	return {
		animation: false,
		...axes(),
		tooltip: {
			trigger: 'axis',
			// Off hides the popup but keeps the line that follows the pointer.
			showContent: hoverValues,
			formatter: (params: unknown) => {
				const first = (params as { dataIndex: number }[])[0];
				const p = chart.points[first.dataIndex];
				if (!p) return '';
				const rows = chart.types
					.map((t, i) => `${esc(t.name)} ${esc(p.by_type[i].text)}`)
					.join('<br>');
				return `<b>${esc(p.date)}</b><br>Net worth ${esc(p.net_worth.text)} ${esc(p.net_worth.currency)}<br>${rows}`;
			}
		},
		series: [
			...stacks,
			{
				name: 'Net worth',
				type: 'line',
				showSymbol: false,
				lineStyle: { width: 3, color: ink },
				itemStyle: { color: ink },
				color: ink,
				data: chart.points.map((p) => [p.date, p.net_worth.amount])
			}
		]
	};
}

/** The Projection screen's lines, with the key their legend uses. */
export const projectionLines = [
	{ key: 'actual', name: 'Actual', color: '--s-type-1', width: 3, type: 'solid' },
	// Actual carried on, so it keeps that line's colour.
	{ key: 'trend', name: 'Trend', color: '--s-type-1', width: 2, type: 'dashed' },
	{ key: 'saving', name: 'Still saving', color: '--s-type-2', width: 2.5, type: 'dashed' },
	{ key: 'coast', name: 'Coast', color: '--s-type-3', width: 2.5, type: 'dotted' },
	{ key: 'goals', name: 'Milestones', color: '--ink', width: 0, type: 'solid' }
] as const;

/** The time axis with the age reached that year under each year's label. */
function ageAxisLabel(birthYear: number) {
	return {
		formatter: (value: number) => {
			const date = new Date(value);
			if (date.getDate() !== 1) return String(date.getDate());
			if (date.getMonth() !== 0) return date.toLocaleString('en', { month: 'short' });
			const year = date.getFullYear();
			return `{year|${year}}\nage ${year - birthYear}`;
		},
		rich: { year: { fontWeight: 'bold' as const } }
	};
}

export function projectionOption(c: ProjectionChart, resolve: Resolve): EChartsOption {
	const ink = resolve('--ink');
	const series = projectionLines.map((line) => {
		const color = resolve(line.color);
		return {
			name: line.name,
			type: 'line',
			color,
			itemStyle: { color },
			lineStyle: { width: line.width, type: line.type, color },
			showSymbol: line.key === 'goals',
			symbol: line.key === 'goals' ? 'diamond' : 'circle',
			symbolSize: line.key === 'goals' ? 11 : 6,
			data: c[line.key].map((p) => [p.date, p.value.amount]),
			// On a line rather than as one, so it never stretches the axis.
			...(line.key === 'actual' && c.target
				? {
						markLine: {
							silent: true,
							symbol: 'none',
							lineStyle: { color: ink, width: 1.5, type: [12, 3] },
							label: { position: 'insideEndTop', formatter: 'Target', color: ink },
							data: [{ yAxis: c.target.amount }]
						}
					}
				: {})
		};
	});
	return {
		animation: false,
		...axes(),
		xAxis: {
			type: 'time',
			min: c.from,
			max: c.to,
			...(c.birth_year ? { axisLabel: ageAxisLabel(c.birth_year) } : {})
		},
		yAxis: { ...axes().yAxis, ...(c.top ? { max: c.top } : {}) },
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) =>
				(params as { seriesIndex: number; dataIndex: number }[])
					.map(({ seriesIndex, dataIndex }) => {
						const fixed = projectionLines[seriesIndex];
						const line = fixed ?? c.series[seriesIndex - projectionLines.length];
						const p = fixed ? c[fixed.key][dataIndex] : c.series[seriesIndex - projectionLines.length]?.points[dataIndex];
						return p
							? `${esc(line.name)} ${esc(p.date)}: <b>${esc(p.value.text)} ${esc(p.value.currency)}</b>`
							: '';
					})
					.filter(Boolean)
					.join('<br>')
		},
		series: [
			...series,
			// The series (spec 033). A dot marks each typed point, not
			// where a line is cut at the chart's edge.
			...c.series.map((line) => {
				const color = resolve(`--s-type-${line.color}`);
				return {
					name: line.name,
					type: 'line',
					color,
					itemStyle: { color },
					lineStyle: { width: 2.5, color },
					symbol: 'circle',
					symbolSize: 8,
					data: line.points.map((p) => ({
						value: [p.date, p.value.amount],
						symbol: p.typed ? 'circle' : 'none'
					}))
				};
			})
		]
	};
}

export function compositionOption(c: Composition, resolve: Resolve): EChartsOption {
	const ring = c.rows.filter((r) => r.in_ring);
	return {
		animation: false,
		tooltip: {
			trigger: 'item',
			formatter: (params: unknown) => {
				const row = ring[(params as { dataIndex: number }).dataIndex];
				return row
					? `${esc(row.type_name)}: ${esc(row.value.text)} ${esc(row.value.currency)} (${esc(row.share ?? '')})`
					: '';
			}
		},
		series: [
			{
				type: 'pie',
				radius: ['58%', '90%'],
				label: { show: false },
				data: ring.map((r) => ({
					name: r.type_name,
					value: r.value.amount,
					itemStyle: { color: resolve(typeColor(r.type_name)) }
				}))
			}
		],
		graphic: {
			type: 'text',
			left: 'center',
			top: 'center',
			style: {
				text: `Net worth\n${c.net_worth.text}`,
				textAlign: 'center',
				fill: resolve('--ink'),
				fontSize: 13
			}
		}
	};
}

function barColor(p: TrendPoint, resolve: Resolve): string {
	// A sign check on the core's text, not arithmetic.
	return p.value.amount.startsWith('-') ? resolve('--down') : resolve('--up');
}

export function trendOption(t: Trend, resolve: Resolve): EChartsOption {
	if (t.kind === 'bars') {
		return {
			animation: false,
			...axes(4),
			xAxis: { type: 'category' },
			tooltip: {
				trigger: 'axis',
				formatter: (params: unknown) => {
					const p = t.points[(params as { dataIndex: number }[])[0].dataIndex];
					return p
						? `<b>${esc(p.date)}</b><br>${esc(p.value.text)} ${esc(p.value.currency)} since ${esc(p.since ?? '')}`
						: '';
				}
			},
			series: [
				{
					type: 'bar',
					data: t.points.map((p) => ({
						value: [p.date, p.value.amount],
						itemStyle: { color: barColor(p, resolve) }
					}))
				}
			]
		};
	}
	const color = resolve(t.type_name ? typeColor(t.type_name) : '--s-debt');
	return {
		animation: false,
		...axes(4),
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const p = t.points[(params as { dataIndex: number }[])[0].dataIndex];
				return p
					? `<b>${esc(p.date)}</b><br>${esc(t.title)} ${esc(p.value.text)} ${esc(p.value.currency)}`
					: '';
			}
		},
		series: [
			{
				type: 'line',
				showSymbol: false,
				lineStyle: { width: 2.5, color },
				itemStyle: { color },
				color,
				areaStyle: { opacity: 0.12, color },
				data: t.points.map((p) => [p.date, p.value.amount])
			}
		]
	};
}

export function accountOption(c: AccountChart, resolve: Resolve): EChartsOption {
	const valueColor = resolve(c.owed ? '--s-debt' : '--s-inv');
	const inkColor = resolve('--ink2');
	const series: Record<string, unknown>[] = [
		{
			name: c.owed ? 'Owed' : 'Value',
			type: 'line',
			color: valueColor,
			itemStyle: { color: valueColor },
			lineStyle: { width: 2.5, color: valueColor },
			data: c.points.map((p) => [p.date, p.value.amount])
		}
	];
	if (c.has_book_value) {
		series.push({
			name: 'Cost basis',
			type: 'line',
			color: inkColor,
			itemStyle: { color: inkColor },
			lineStyle: { type: 'dashed', width: 2, color: inkColor },
			data: c.points.filter((p) => p.book_value).map((p) => [p.date, p.book_value!.amount])
		});
	}
	return {
		animation: false,
		...axes(),
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const p = c.points[(params as { dataIndex: number }[])[0].dataIndex];
				if (!p) return '';
				const book = p.book_value
					? `<br>Cost basis ${esc(p.book_value.text)} ${esc(p.book_value.currency)}`
					: '';
				return `<b>${esc(p.date)}</b><br>${c.owed ? 'Owed' : 'Value'} ${esc(p.value.text)} ${esc(p.value.currency)}${book}`;
			}
		},
		series
	};
}

// --- Spec 024: yearly growth, assets and appreciation, allocation ---------

/** Colours for asset classes, taken by the class's position; grey for none. */
const classPalette = [
	'#3b6fd4',
	'#e08a1e',
	'#2a9d8f',
	'#9b5de5',
	'#d1495b',
	'#6a994e',
	'#00a6d6',
	'#b5838d'
];

/** The colour of an asset class, from its position among the top-level classes. */
export function classColor(index: number | null | undefined): string {
	if (index === null || index === undefined) return '#9aa0a6';
	return classPalette[index % classPalette.length];
}

/** Axis ticks for shares (fractions): 0%, 50%, 100%. Tick positions only. */
function percentTick(value: number): string {
	return `${Math.round(value * 100)}%`;
}

export type GrowthMetric = 'avg_monthly' | 'yoy_change' | 'yoy' | 'avg_monthly_2y' | 'current_monthly';

/** One growth figure over time; `percent` when the values are percentages. */
export function growthOption(
	name: string,
	points: { date: string; value: string; text: string }[],
	percent: boolean,
	resolve: Resolve
): EChartsOption {
	const base = axes(4);
	return {
		animation: false,
		...base,
		yAxis: percent
			? { type: 'value', splitNumber: 4, axisLabel: { formatter: (v: number) => `${v}%` } }
			: base.yAxis,
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const p = points[(params as { dataIndex: number }[])[0].dataIndex];
				return p ? `<b>${esc(p.date)}</b><br>${esc(p.text)}` : '';
			}
		},
		series: [
			{
				name,
				type: 'line',
				data: points.map((p) => [p.date, p.value]),
				lineStyle: { color: resolve('--accent') },
				itemStyle: { color: resolve('--accent') }
			}
		]
	};
}

export function yoyOption(card: YoyChart, resolve: Resolve): EChartsOption {
	return {
		animation: false,
		...axes(4),
		xAxis: { type: 'category' },
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const b = card.bars[(params as { dataIndex: number }[])[0].dataIndex];
				return b
					? `<b>${esc(b.date)}</b><br>${esc(b.text)}<br>${esc(b.change.text)} ${esc(b.change.currency)} over the year`
					: '';
			}
		},
		yAxis: {
			type: 'value',
			splitNumber: 4,
			axisLabel: { formatter: (v: number) => `${v}%` }
		},
		series: [
			{
				type: 'bar',
				data: card.bars.map((b) => ({
					value: [b.date, b.percent],
					itemStyle: { color: resolve(b.positive ? '--up' : '--down') }
				}))
			}
		]
	};
}

export function appreciationOption(card: AppreciationChart, resolve: Resolve): EChartsOption {
	const series = [
		{
			name: 'Cost basis',
			color: resolve('--s-oth'),
			pick: 'book_value' as const
		},
		{
			name: 'Appreciation',
			color: resolve('--s-veh'),
			pick: 'appreciation' as const
		}
	];
	return {
		animation: false,
		...axes(4),
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const p = card.points[(params as { dataIndex: number }[])[0].dataIndex];
				if (!p) return '';
				return `<b>${esc(p.date)}</b><br>Cost basis ${esc(p.book_value.text)}<br>Appreciation ${esc(p.appreciation.text)}<br>Together ${esc(p.total.text)} ${esc(p.total.currency)}`;
			}
		},
		series: series.map((s) => ({
			name: s.name,
			type: 'line',
			stack: 'worth',
			showSymbol: false,
			areaStyle: { opacity: 0.85, color: s.color },
			lineStyle: { width: 0 },
			itemStyle: { color: s.color },
			color: s.color,
			data: card.points.map((p) => [p.date, p[s.pick].amount])
		}))
	};
}

export function classPieOption(pie: ClassPie, resolve: Resolve): EChartsOption {
	return {
		animation: false,
		tooltip: {
			trigger: 'item',
			formatter: (params: unknown) => {
				const s = pie.slices[(params as { dataIndex: number }).dataIndex];
				return s
					? `${esc(s.label)}: ${esc(s.amount.text)} ${esc(s.amount.currency)} (${esc(s.share_text)})`
					: '';
			}
		},
		series: [
			{
				type: 'pie',
				radius: ['58%', '90%'],
				label: { show: false },
				data: pie.slices.map((s) => ({
					name: s.label,
					value: s.amount.amount,
					itemStyle: { color: classColor(s.color_index) }
				}))
			}
		],
		graphic: {
			type: 'text',
			left: 'center',
			top: 'center',
			style: {
				text: `Total\n${pie.total.text}`,
				textAlign: 'center',
				fill: resolve('--ink'),
				fontSize: 13
			}
		}
	};
}

export function classHistoryOption(card: ClassHistory, _resolve: Resolve): EChartsOption {
	return {
		animation: false,
		grid: { left: 8, right: 16, top: 12, bottom: 8, containLabel: true },
		xAxis: { type: 'category', data: card.columns.map((c) => c.date) },
		yAxis: { type: 'value', axisLabel: { formatter: percentTick } },
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const col = card.columns[(params as { dataIndex: number }[])[0].dataIndex];
				if (!col) return '';
				const rows = card.classes
					.map(
						(c, i) =>
							`${esc(c.label)} ${esc(col.share_texts[i])} (${esc(col.amounts[i].text)} ${esc(col.amounts[i].currency)})`
					)
					.join('<br>');
				return `<b>${col.estimated ? '≈ ' : ''}${esc(col.date)}</b><br>${rows}`;
			}
		},
		series: card.classes.map((c, i) => ({
			name: c.label,
			type: 'bar',
			stack: 'classes',
			itemStyle: { color: classColor(c.color_index) },
			color: classColor(c.color_index),
			data: card.columns.map((col) => col.shares[i])
		}))
	};
}

// --- Spec 036: income ------------------------------------------------------

export type ShareKey = 'savings_share' | 'investment_share';
type IncomeSeries = {
	key: Exclude<keyof IncomeChartYear, 'year' | 'so_far' | ShareKey>;
	name: string;
	color: string;
	/** The part's share of the stack, written in it and on hover. */
	share?: ShareKey;
};

export const incomeLines: IncomeSeries[] = [
	{ key: 'gross', name: 'Gross', color: '--s-type-2' },
	{ key: 'salary', name: 'Salary', color: '--s-type-7' },
	{ key: 'net', name: 'Net', color: '--accent' },
	{ key: 'take_home', name: 'Take home', color: '--s-type-3' },
	{ key: 'capital_gains', name: 'Capital gains', color: '--s-type-9' }
];

export const growthBars: IncomeSeries[] = [
	{ key: 'savings_growth', name: 'Savings growth', color: '--s-type-2', share: 'savings_share' },
	{
		key: 'investment_growth',
		name: 'Investment growth',
		color: '--s-type-3',
		share: 'investment_share'
	}
];

function yearly(
	type: 'line' | 'bar',
	lines: IncomeSeries[],
	years: IncomeChartYear[],
	resolve: Resolve,
	labels = false
): EChartsOption {
	const label = (y: IncomeChartYear) => (y.so_far ? `${y.year} so far` : String(y.year));
	// A share is written only in a part tall enough to hold it. Amounts are
	// numbers here only to compare heights, as the chart itself does.
	const stacks = years.map((y) => lines.map((line) => Number(y[line.key]?.amount ?? 0)));
	const top = Math.max(0, ...stacks.map((s) => s.reduce((t, v) => t + Math.max(v, 0), 0)));
	const bottom = Math.min(0, ...stacks.map((s) => s.reduce((t, v) => t + Math.min(v, 0), 0)));
	const room = (top - bottom) * 0.06;
	return {
		animation: false,
		...axes(4),
		xAxis: {
			type: 'category',
			data: years.map(label),
			// The last year is always named: "so far" must show.
			axisLabel: { showMaxLabel: true, hideOverlap: true }
		},
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const y = years[(params as { dataIndex: number }[])[0].dataIndex];
				if (!y) return '';
				const rows = lines.flatMap((line) => {
					const value = y[line.key];
					const share = line.share && y[line.share];
				if (!value) return [];
				const part = share ? ` (${share})` : '';
				return [`${line.name} ${esc(value.text)} ${esc(value.currency)}${part}`];
				});
				return [`<b>${esc(label(y))}</b>`, ...rows].join('<br>');
			}
		},
		series: lines.map((line) => {
			const color = resolve(line.color);
			return {
				name: line.name,
				type,
				color,
				itemStyle: { color },
				...(type === 'line'
					? { lineStyle: { width: 2.5, color }, symbol: 'circle', symbolSize: 7, connectNulls: true }
					: { stack: 'growth', barMaxWidth: 60 }),
				...(labels && line.share
					? {
							label: {
								show: true,
								color: '#fff',
								fontWeight: 600,
								formatter: (p: { dataIndex: number }) => {
									const y = years[p.dataIndex];
									const tall = Number(y?.[line.key]?.amount ?? 0) > room;
									return (tall && y[line.share!]) || '';
								}
							}
						}
					: {}),
				data: years.map((y) => y[line.key]?.amount ?? null)
			};
		})
	};
}

export function incomeByYearOption(years: IncomeChartYear[], resolve: Resolve): EChartsOption {
	return yearly('line', incomeLines, years, resolve);
}

/** Stacked, with negative parts below zero. `labels` writes each part's share
 * in it. */
export function growthSourceOption(
	years: IncomeChartYear[],
	resolve: Resolve,
	labels = false
): EChartsOption {
	return yearly('bar', growthBars, years, resolve, labels);
}

const flowColors: Record<string, string> = {
	source: '--s-type-2',
	deductions: '--down',
	saving: '--accent',
	spending: '--s-type-3',
	balance: '--ink2'
};

/** Pixels wide enough for the longest name and amount, at 12px. */
function gutter(boxes: IncomeDiagram['boxes']): number {
	const longest = Math.max(0, ...boxes.map((b) => b.name.length + b.text.length + 2));
	return Math.max(120, longest * 7 + 16);
}

/** What is written beside a money-flow box and shown on hover. */
export type FlowShow = 'amounts' | 'percent' | 'hidden';

/** A money-flow diagram: the core's boxes and bands, in its order. */
export function moneyFlowOption(
	diagram: IncomeDiagram,
	resolve: Resolve,
	show: FlowShow = 'amounts'
): EChartsOption {
	const figure = (item: { text: string; percent: string }) =>
		show === 'amounts' ? `$${item.text}` : show === 'percent' ? item.percent : '';
	const color = (tone: string) => resolve(flowColors[tone] ?? '--ink2');
	// The core's ids name the boxes: two can share a name.
	const boxes = new Map(diagram.boxes.map((b) => [b.id, b]));
	const name = (id: string) => boxes.get(id)?.name ?? id;
	const last = Math.max(...diagram.boxes.map((b) => b.column));
	return {
		animation: false,
		tooltip: {
			trigger: 'item',
			formatter: (params: unknown) => {
				const p = params as {
					dataType: string;
					data: { name?: string; source?: string; target?: string; figure: string };
				};
				const what =
					p.dataType === 'edge'
						? `${name(p.data.source!)} to ${name(p.data.target!)}`
						: name(p.data.name!);
				return `${esc(what)} ${esc(p.data.figure)}`.trim();
			}
		},
		series: {
			type: 'sankey',
			// Room for the names: the first column's are on its left.
			left: gutter(diagram.boxes.filter((b) => b.column === 0)),
			right: gutter(diagram.boxes.filter((b) => b.column === last)),
			top: 8,
			bottom: 8,
			nodeGap: 14,
			nodeWidth: 14,
			// Keeps the core's order down each column.
			layoutIterations: 0,
			nodeAlign: 'left',
			draggable: false,
			label: {
				color: resolve('--ink'),
				fontSize: 12,
				// The bands pass behind the middle columns' names.
				textBorderColor: resolve('--bg'),
				textBorderWidth: 3,
				rich: { v: { color: resolve('--ink2'), fontSize: 12 } },
				formatter: (params: unknown) => {
					const box = boxes.get((params as { name: string }).name);
					// Braces would be read as styling.
					if (!box) return '';
					const named = box.name.replace(/[{}|]/g, ' ');
					return show === 'hidden' ? named : `${named} {v|${figure(box)}}`;
				}
			},
			data: diagram.boxes.map((b) => ({
				name: b.id,
				depth: b.column,
				figure: figure(b),
				itemStyle: { color: color(b.tone), borderWidth: 0 },
				label: { position: b.column === 0 ? 'left' : 'right' }
			})),
			links: diagram.bands.map((b) => ({
				source: b.from,
				target: b.to,
				value: b.value,
				figure: figure(b),
				lineStyle: { color: color(b.tone), opacity: 0.3, curveness: 0.5 }
			}))
		}
	};
}

/** The retirement chart's lines, with the key their legend uses (spec 048). */
export const simulationLines = {
	random: [
		{ key: 'good', name: 'Good (1 in 10 do better)', color: '--s-type-1' },
		{ key: 'typical', name: 'Typical', color: '--accent-ink' },
		{ key: 'bad', name: 'Bad (1 in 10 do worse)', color: '--s-type-3' }
	],
	past: [
		{ key: 'best', name: 'Best', color: '--s-type-1' },
		{ key: 'middle', name: 'Middle', color: '--accent-ink' },
		{ key: 'tenth', name: 'Bad', color: '--s-type-3' },
		{ key: 'worst', name: 'Worst', color: '--down' },
		{ key: 'pick', name: 'Your pick', color: '--s-type-7' }
	]
} as const;

export type Markets = keyof typeof simulationLines;

type AgeLine = {
	key: string;
	name: string;
	color: string;
	/** `[age, amount]` pairs. */
	data: [number, number][];
};

/** The lines of one run, each as ages and amounts. */
export function simulationData(run: SimulationRun, markets: Markets, pick: number): AgeLine[] {
	const at = (from: number, values: string[]) =>
		values.map((v, i): [number, number] => [from + i, Number(v)]);
	if (markets === 'random') {
		return simulationLines.random.map((l) => ({ ...l, data: at(run.age, run[l.key]) }));
	}
	// Past markets start at retirement; before it, the typical random years.
	const until = run.typical.slice(0, run.retire_age - run.age + 1);
	const saving = {
		key: 'saving',
		name: 'Until retirement',
		color: '--ink2',
		data: at(run.age, until)
	};
	return [
		saving,
		...simulationLines.past.flatMap((l) => {
			const line = l.key === 'pick' ? run.years.find((y) => y.year === pick) : run[l.key];
			return line ? [{ ...l, data: at(run.retire_age, line.values) }] : [];
		})
	];
}

/**
 * The top of the amount axis between two ages. The best line can end far above
 * the rest, so it doesn't set the scale alone: it may run off the top. The
 * figures are only compared to place the axis.
 */
export function simulationTop(lines: AgeLine[], from: number, to: number): number | undefined {
	const most = (of: AgeLine[]) =>
		Math.max(0, ...of.flatMap((l) => l.data.filter(([a]) => a >= from && a <= to).map(([, v]) => v)));
	const all = most(lines) * 1.05;
	const rest = most(lines.filter((l) => l.key !== 'good' && l.key !== 'best')) * 1.4;
	const top = rest > 0 ? Math.min(all, rest) : all;
	return top > 0 ? niceCeil(top) : undefined;
}

/** The next round figure at or above `value`, so the top label reads well. */
function niceCeil(value: number): number {
	const step = 10 ** Math.floor(Math.log10(value)) / 2;
	return Math.ceil(value / step) * step;
}

export function simulationOption(
	run: SimulationRun,
	markets: Markets,
	pick: number,
	resolve: Resolve
): EChartsOption {
	const lines = simulationData(run, markets, pick);
	const line = (l: AgeLine, i: number) => {
		const color = resolve(l.color);
		return {
			name: l.name,
			type: 'line',
			color,
			itemStyle: { color },
			lineStyle: { width: 2.5, color, type: l.key === 'pick' ? 'dashed' : 'solid' },
			showSymbol: false,
			data: l.data,
			...(i === 0
				? {
						markLine: {
							silent: true,
							symbol: 'none',
							lineStyle: { color: resolve('--ink2'), type: 'dashed', width: 1 },
							label: { formatter: 'retire', color: resolve('--ink2') },
							data: [{ xAxis: run.retire_age }]
						}
					}
				: {})
		};
	};
	// The band between bad and good: two stacked areas, the lower one unseen.
	// Its heights are only drawn.
	const band = () => {
		const [good, , bad] = lines;
		const area = (data: [number, number][], opacity: number) => ({
			type: 'line',
			stack: 'band',
			silent: true,
			showSymbol: false,
			lineStyle: { width: 0 },
			areaStyle: { color: resolve(good.color), opacity },
			tooltip: { show: false },
			data
		});
		return [
			area(bad.data, 0),
			area(
				good.data.map(([a, v], i): [number, number] => [a, v - bad.data[i][1]]),
				0.15
			)
		];
	};
	return {
		animation: false,
		...axes(),
		xAxis: {
			type: 'value',
			min: run.age,
			max: run.last_age,
			minInterval: 1,
			splitLine: { show: false },
			axisLabel: { formatter: (v: number) => `age ${v}` }
		},
		grid: { ...axes().grid, top: 24 },
		yAxis: {
			...axes().yAxis,
			axisLabel: { formatter: (v: number) => `$${compactTick(v)}` },
			min: 0,
			max: simulationTop(lines, run.age, run.last_age)
		},
		tooltip: {
			trigger: 'axis',
			formatter: (params: unknown) => {
				const shown = (params as { seriesName?: string; value: [number, number] }[]).filter((p) =>
					lines.some((l) => l.name === p.seriesName)
				);
				if (!shown.length) return '';
				const rows = shown.map((p) => `${esc(p.seriesName!)}: <b>$${compactTick(p.value[1])}</b>`);
				return `Age ${shown[0].value[0]}<br>${rows.join('<br>')}`;
			}
		},
		series: [...lines.map(line), ...(markets === 'random' ? band() : [])]
	};
}
