// Panning a chart over time (spec 030): the chart is given all of history and
// shows the part its range covers, which can then be moved left and right.
// Amounts are only compared to place the ends of an axis, never shown, stored
// or added up as money.

import type { NetWorthChart } from './bindings.ts';
import type { EChartsOption } from './echarts.ts';

/** The part a chart opens on: axis values (dates) or positions in the data. */
export type Pan = {
	/** A new key, such as another range, puts the chart back at the latest. */
	key: string;
	from: string | number;
	to: string | number;
	/** The chart opens at its latest end and stays there as data arrives.
	 * `false` for one that opens in the middle, around today. */
	follows?: boolean;
	/** The ends of the value axis for what is on screen, given the first and
	 * last time shown. Without it the axis fits all the data. */
	fit?: (from: number, to: number) => Ends;
};

/** The visible part, in percent of the whole. */
/** A value axis's ends. One left out is the chart's own to pick. */
export type Ends = { min?: number; max?: number };

export type Zoom = { start: number; end: number };

/** A place the chart was moved to, as axis values, so new data doesn't move it. */
export type Place = { startValue: number; endValue: number };

/** `option` opened on `pan`, draggable, with a scrollbar under it. */
export function withPan(option: EChartsOption, pan: Pan, held: Place | null): EChartsOption {
	const at = held ?? { startValue: pan.from, endValue: pan.to };
	// `none` keeps the lines running off both edges, and the value axis still.
	const both = { ...at, zoomLock: true, filterMode: 'none' };
	return {
		...option,
		grid: { ...(option.grid as object), bottom: 30 },
		dataZoom: [
			// The wheel is left to scroll the page; Chart.svelte pans on a
			// sideways swipe.
			{ ...both, type: 'inside', zoomOnMouseWheel: false, moveOnMouseWheel: false },
			{
				...both,
				type: 'slider',
				height: 14,
				bottom: 4,
				brushSelect: false,
				showDetail: false,
				showDataShadow: false,
				// The width is the range's, so there are no ends to drag.
				handleSize: 0,
				borderColor: 'transparent',
				backgroundColor: 'rgba(128, 128, 128, 0.12)',
				fillerColor: 'rgba(128, 128, 128, 0.45)'
			}
		]
	};
}

/** `zoom` moved by `share` of its own width, stopping at either end. */
export function shifted(zoom: Zoom, share: number): Zoom {
	const width = zoom.end - zoom.start;
	const start = Math.min(Math.max(zoom.start + share * width, 0), 100 - width);
	return { start, end: start + width };
}

/**
 * All of history's `points` for a time axis, and the part to open on: the
 * dates of `ranged`. `ranged` starts on the range's first day, which may not
 * be one of the dates in all of history, so it is added.
 */
export function panDates<P extends { date: string }>(
	all: P[],
	ranged: P[],
	key: string
): { points: P[]; pan: Pan | undefined } {
	const first = ranged[0];
	const last = ranged.at(-1);
	if (!first || !last || !all.length || first.date <= all[0].date) {
		return { points: all, pan: undefined };
	}
	const points = all.some((p) => p.date === first.date)
		? all
		: [...all, first].sort((a, b) => a.date.localeCompare(b.date));
	return { points, pan: { key, from: first.date, to: last.date } };
}

/**
 * The same for a chart with one column per date: open on the last `shown`,
 * or on two when the range has one, as a window of one column can't move.
 */
export function panColumns(total: number, shown: number, key: string): Pan | undefined {
	const width = Math.max(shown, 2);
	return shown > 0 && width < total ? { key, from: total - width, to: total - 1 } : undefined;
}

/** The large chart: all of history, opened on the dates of `ranged`. */
export function panNetWorth(
	all: NetWorthChart,
	ranged: NetWorthChart,
	key: string
): { chart: NetWorthChart; pan: Pan | undefined } {
	// The range has only the types it saw; its first point is read by name.
	const first = ranged.points.slice(0, 1).map((p) => ({
		...p,
		by_type: all.types.map((t) => {
			const i = ranged.types.findIndex((x) => x.name === t.name);
			return i < 0 ? { amount: '0', currency: p.net_worth.currency, text: '0.00' } : p.by_type[i];
		})
	}));
	const { points, pan } = panDates(all.points, [...first, ...ranged.points.slice(1)], key);
	return { chart: { ...all, points }, pan };
}

/** A date such as `2026-03-31` as the time axis reads it: local midnight. */
export function timeOf(date: string | number): number {
	return typeof date === 'string' ? Date.parse(`${date}T00:00:00`) : date;
}

/**
 * How high a chart reaches between two times, and how far below zero. A line
 * also counts where it crosses an edge.
 */
export function ends(
	lines: { joined: boolean; points: { date: string; value: { amount: string } }[] }[],
	from: number,
	to: number
): Ends {
	let top = 0;
	let bottom = 0;
	const see = (value: number) => {
		top = Math.max(top, value);
		bottom = Math.min(bottom, value);
	};
	for (const { joined, points } of lines) {
		const at = points.map((p) => [timeOf(p.date), Number(p.value.amount)]);
		at.forEach(([time, value], i) => {
			if (time >= from && time <= to) see(value);
			const next = at[i + 1];
			if (!joined || !next) return;
			for (const edge of [from, to]) {
				if (time < edge && edge < next[0]) {
					see(value + ((next[1] - value) * (edge - time)) / (next[0] - time));
				}
			}
		});
	}
	// A little room past the line.
	return { min: bottom < 0 ? bottom * 1.05 : undefined, max: top > 0 ? top * 1.05 : undefined };
}
