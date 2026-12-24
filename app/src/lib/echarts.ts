// The only file that imports ECharts. Everything else draws through
// createChart, so component tests can replace this module and never run
// ECharts in jsdom.

import { init, use } from 'echarts/core';
import type { EChartsCoreOption } from 'echarts/core';
import { BarChart, LineChart, PieChart, SankeyChart } from 'echarts/charts';
import {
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
};

/** Starts a chart inside `el`, drawn as SVG. */
export function createChart(el: HTMLElement): ChartHandle {
	const chart = init(el, null, { renderer: 'svg' });
	return {
		setOption: (option, opts) => chart.setOption(option, opts),
		resize: () => chart.resize(),
		dispose: () => chart.dispose(),
		onClick: (handler) => {
			chart.on('click', (params) => handler(params.dataIndex));
		}
	};
}
