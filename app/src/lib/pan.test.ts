import { expect, test } from 'vitest';
import { ends, panColumns, panDates, shifted, timeOf, withPan } from './pan.ts';

const on = (...dates: string[]) => dates.map((date) => ({ date }));

test('a range opens on its own dates, over all of history', () => {
	const all = on('2020-01-31', '2025-03-31', '2026-06-30');
	const ranged = on('2025-06-30', '2026-06-30');
	const { points, pan } = panDates(all, ranged, '1y');
	// The range's first day is added to the history.
	expect(points.map((p) => p.date)).toEqual([
		'2020-01-31',
		'2025-03-31',
		'2025-06-30',
		'2026-06-30',
	]);
	expect(pan).toEqual({ key: '1y', from: '2025-06-30', to: '2026-06-30' });
});

test('there is nothing to move when the range holds all of history', () => {
	const all = on('2026-01-31', '2026-06-30');
	expect(panDates(all, all, '5y').pan).toBeUndefined();
	expect(panColumns(4, 4, '5y')).toBeUndefined();
	expect(panColumns(10, 4, '1y')).toEqual({ key: '1y', from: 6, to: 9 });
	// One column can't be moved, so a second comes with it.
	expect(panColumns(10, 1, '1y')).toEqual({ key: '1y', from: 8, to: 9 });
	expect(panColumns(2, 1, '1y')).toBeUndefined();
});

test('a move keeps the width and stops at either end', () => {
	const zoom = { start: 60, end: 80 };
	expect(shifted(zoom, -0.5)).toEqual({ start: 50, end: 70 });
	expect(shifted(zoom, 5)).toEqual({ start: 80, end: 100 });
	expect(shifted(zoom, -10)).toEqual({ start: 0, end: 20 });
});

test('a held place wins over the range', () => {
	const pan = { key: '1y', from: 6, to: 9 };
	const zooms = (held: { startValue: number; endValue: number } | null) =>
		withPan({ grid: { left: 8 } }, pan, held).dataZoom as object[];
	expect(zooms(null)[0]).toMatchObject({
		startValue: 6,
		endValue: 9,
		zoomLock: true,
	});
	expect(zooms({ startValue: 1, endValue: 4 })[1]).toMatchObject({
		startValue: 1,
		endValue: 4,
		type: 'slider'
	});
});

test('the axis fits the lines on screen, where they cross its edges too', () => {
	const at = (date: string, amount: string) => ({ date, value: { amount } });
	const line = [at('2026-01-01', '100'), at('2028-01-01', '-300'), at('2030-01-01', '9000')];
	const lines = [{ joined: true, points: line }];
	const fitted = ends(lines, timeOf('2025-01-01'), timeOf('2027-01-01'));
	expect(fitted.max).toBeCloseTo(105);
	// Half way down to -300 at the right edge.
	expect(fitted.min).toBeLessThan(-90);
	expect(fitted.min).toBeGreaterThan(-120);
	expect(ends(lines, timeOf('2031-01-01'), timeOf('2032-01-01'))).toEqual({});
});
