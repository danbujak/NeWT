<script lang="ts">
	import { createChart, type ChartHandle, type EChartsOption } from './echarts.ts';
	import { shifted, withPan, type Pan, type Place } from './pan.ts';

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
		/** Set on a chart that can be moved left and right. */
		pan?: Pan;
	};
	let { option, label, height = 220, onpick, pan }: Props = $props();

	let el: HTMLDivElement;
	let probe: HTMLSpanElement;
	let chart: ChartHandle | null = null;
	/** Bumped when the system switches between light and dark. */
	let theme = $state(0);
	/** Where the chart was moved to, so that drawing it again keeps the place. */
	let held: (Place & { key: string }) | null = null;

	function remember() {
		const zoom = chart?.getZoom();
		// At the latest end there is nothing to hold: it follows new data.
		held =
			pan && zoom && zoom.end < 99.9
				? { key: pan.key, startValue: zoom.startValue, endValue: zoom.endValue }
				: null;
	}

	/** A sideways swipe or wheel moves the chart; up and down scrolls the page. */
	function swipe(e: WheelEvent) {
		if (!pan || Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
		const zoom = chart?.getZoom();
		if (!zoom || !el.clientWidth) return;
		e.preventDefault();
		const next = shifted(zoom, e.deltaX / el.clientWidth);
		chart?.setZoom(next.start, next.end);
	}

	function resolve(cssVar: string): string {
		const name = cssVar.startsWith('var(') ? cssVar.slice(4, -1) : cssVar;
		probe.style.color = `var(${name})`;
		return getComputedStyle(probe).color;
	}

	$effect(() => {
		chart = createChart(el);
		chart.onClick((i) => onpick?.(i));
		chart.onZoom(remember);
		el.addEventListener('wheel', swipe, { passive: false });
		const observer =
			typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => chart?.resize());
		observer?.observe(el);
		const media = window.matchMedia?.('(prefers-color-scheme: dark)');
		const onTheme = () => theme++;
		media?.addEventListener?.('change', onTheme);
		return () => {
			observer?.disconnect();
			el.removeEventListener('wheel', swipe);
			media?.removeEventListener?.('change', onTheme);
			chart?.dispose();
			chart = null;
		};
	});

	$effect(() => {
		theme;
		let next = option(resolve);
		// Another range or currency starts at the latest again.
		if (held && held.key !== pan?.key) held = null;
		if (pan) {
			const place = held && { startValue: held.startValue, endValue: held.endValue };
			next = withPan(next, pan, place);
		}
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
