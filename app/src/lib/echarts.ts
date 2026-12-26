// The only file that imports ECharts. Everything else draws through
// createChart, so component tests can replace this module and never run
// ECharts in jsdom.

import { init, use } from 'echarts/core';
import type { EChartsCoreOption } from 'echarts/core';
import { BarChart, LineChart, PieChart, SankeyChart } from 'echarts/charts';
import {
	DataZoomComponent,
	GraphicComponent,
	GridComponent,
	MarkLineComponent,
	TooltipComponent
} from 'echarts/components';
import { SVGRenderer } from 'echarts/renderers';

use([
	LineChart,
	BarChart,
	PieChart,
	SankeyChart,
	GridComponent,
	TooltipComponent,
	DataZoomComponent,
	GraphicComponent,
	MarkLineComponent,
	SVGRenderer
]);

export type EChartsOption = EChartsCoreOption;

export type ChartHandle = {
	setOption(option: EChartsOption, opts?: { notMerge?: boolean }): void;
	resize(): void;
	dispose(): void;
	/** Calls `handler` with the index of the data point that was clicked. */
	onClick(handler: (dataIndex: number) => void): void;
	/** The visible part of a chart that pans, in percent. */
	getZoom(): { start: number; end: number; startValue: number; endValue: number } | null;
	setZoom(start: number, end: number): void;
	/** Moves the ends of the value axis, leaving the rest as it is. */
	setEnds(ends: { min?: number; max?: number }): void;
	/** Calls `handler` after the visible part moved. */
	onZoom(handler: () => void): void;
};

/** Starts a chart inside `el`, drawn as SVG. */
export function createChart(el: HTMLElement): ChartHandle {
	const chart = init(el, null, { renderer: 'svg' });
	const getZoom = () => {
		type Held = { start: number; end: number; startValue: number; endValue: number };
		const zoom = (chart.getOption()?.dataZoom as Held[])?.[0];
		if (!zoom) return null;
		const { start, end, startValue, endValue } = zoom;
		return { start, end, startValue, endValue };
	};
	return {
		getZoom,
		setZoom: (start, end) => chart.dispatchAction({ type: 'dataZoom', start, end }),
		setEnds: ({ min, max }) => chart.setOption({ yAxis: { min: min ?? null, max: max ?? null } }),
		onZoom: (handler) => {
			chart.on('datazoom', handler);
		},
		setOption: (option, opts) => chart.setOption(option, opts),
		resize: () => chart.resize(),
		dispose: () => chart.dispose(),
		onClick: (handler) => {
			chart.on('click', (params) => handler(params.dataIndex));
		}
	};
}
