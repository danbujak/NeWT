<script lang="ts">
	import { createChart, type ChartHandle, type EChartsOption } from './echarts.ts';

	// Every chart in the app is one of these: a div that ECharts draws into.
	// `option` is built by a function in charts.ts from the core's data. It
	// receives `resolve`, which turns a CSS variable such as '--s-inv' (or
	// 'var(--s-inv)') into the colour it has right now, because ECharts can't
	// read the light-dark() colours the variables hold.

	type Props = {
		option: (resolve: (cssVar: string) => string) => EChartsOption;
		/** What a screen reader says about the chart. */
		label: string;
		height?: number;
		/** Called with the index of a clicked data point. */
		onpick?: (dataIndex: number) => void;
	};
	let { option, label, height = 220, onpick }: Props = $props();

	let el: HTMLDivElement;
	let probe: HTMLSpanElement;
	let chart: ChartHandle | null = null;
	/** Bumped when the system switches between light and dark. */
	let theme = $state(0);

	function resolve(cssVar: string): string {
		const name = cssVar.startsWith('var(') ? cssVar.slice(4, -1) : cssVar;
		probe.style.color = `var(${name})`;
		return getComputedStyle(probe).color;
	}

	$effect(() => {
		chart = createChart(el);
		chart.onClick((i) => onpick?.(i));
		const observer =
			typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => chart?.resize());
		observer?.observe(el);
		const media = window.matchMedia?.('(prefers-color-scheme: dark)');
		const onTheme = () => theme++;
		media?.addEventListener?.('change', onTheme);
		return () => {
			observer?.disconnect();
			media?.removeEventListener?.('change', onTheme);
			chart?.dispose();
			chart = null;
		};
	});

	$effect(() => {
		theme;
		const next = option(resolve);
		chart?.setOption(next, { notMerge: true });
	});
</script>

<div bind:this={el} role="img" aria-label={label} style="height:{height}px"></div>
<span bind:this={probe} class="probe" aria-hidden="true"></span>

<style>
	.probe {
		position: absolute;
		visibility: hidden;
		width: 0;
		height: 0;
	}
</style>
