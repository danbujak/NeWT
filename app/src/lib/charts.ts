// Turns the core's chart data into ECharts options. These functions map
// fields and pick colours; they do no arithmetic on amounts. Values go to
// ECharts as the core's exact decimal strings, and every number a person
// reads (tooltips) is the core's own text. Stacking is ECharts' job.

import type { AccountChart, Composition, NetWorthChart, Trend, TrendPoint } from './bindings.ts';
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

export function netWorthOption(chart: NetWorthChart, resolve: Resolve): EChartsOption {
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
				text: `Assets\n${c.assets_total.text}`,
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
			name: 'Book value',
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
					? `<br>Book value ${esc(p.book_value.text)} ${esc(p.book_value.currency)}`
					: '';
				return `<b>${esc(p.date)}</b><br>${c.owed ? 'Owed' : 'Value'} ${esc(p.value.text)} ${esc(p.value.currency)}${book}`;
			}
		},
		series
	};
}
