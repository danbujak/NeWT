import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Projection from './Projection.svelte';
import type { ProjectionScreen } from './bindings.ts';
import { amount, fakeCore } from './testing.ts';

vi.mock('./echarts.ts', () => ({
	createChart: () => ({ setOption: () => {}, resize: () => {}, dispose: () => {}, onClick: () => {}, onZoom: () => {}, setEnds: () => {} })
}));

afterEach(() => clearMocks());

const addSeries = vi.fn();

const shown: ProjectionScreen = {
	display_currency: 'CAD',
	input: {
		target: '5000',
		saving: '100',
		growth: '6',
		birth_year: ''
	},
	today_value: amount('1,000.00'),
	reach_saving: '2040 · age 50',
	reach_coast: 'Not within 100 years',
	reach_trend: '2033 · age 43',
	note: null,
	chart: null
};

test('shows when the target is reached and the message beside a refused field', async () => {
	const calls = fakeCore({
		projection_screen: (args: Record<string, unknown>) => {
			const typed = args.typed as ProjectionScreen['input'] | null;
			if (typed?.growth === '500') throw { field: 'growth', message: 'use a percent from -50 to 100' };
			return shown;
		},
		save_projection: null
	});
	render(Projection, { addSeries });
	expect(await screen.findByText('2040 · age 50')).toBeInTheDocument();
	expect(screen.getByText('Not within 100 years')).toBeInTheDocument();
	expect(screen.getByText('Reach target, trendline').nextElementSibling).toHaveTextContent('2033 · age 43');

	const growth = screen.getByLabelText('Growth per year');
	await fireEvent.input(growth, { target: { value: '500' } });
	expect(await screen.findByRole('alert')).toHaveTextContent('use a percent from -50 to 100');
	expect(screen.getByText('2040 · age 50')).toBeInTheDocument();

	await fireEvent.input(growth, { target: { value: '7' } });
	await fireEvent.change(growth);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_projection',
			args: { input: { ...shown.input, growth: '7' }, shown: shown.input, currency: 'CAD' }
		})
	);
});

test('a line is switched off from the legend, and a series is added on Targets', async () => {
	const chart = {
		from: '2025-01-01',
		to: '2031-01-01',
		legend: [{ key: 'coast', name: 'Coast', shown: true, color: null }],
		actual: [],
		trend: [],
		saving: [],
		coast: [],
		goals: [],
		series: [],
		target: null,
		top: null,
		target_above: false
	};
	const calls = fakeCore({ projection_screen: { ...shown, chart }, show_line: null });
	render(Projection, { addSeries });
	await fireEvent.click(await screen.findByRole('button', { name: 'Coast' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'show_line', args: { key: 'coast', shown: false } })
	);
	await fireEvent.click(screen.getByRole('button', { name: '+ Add series' }));
	expect(addSeries).toHaveBeenCalled();
});

test('an emptied field keeps the chart on its saved figure', async () => {
	const calls = fakeCore({ projection_screen: shown, save_projection: null });
	render(Projection, { addSeries });
	const growth = await screen.findByLabelText('Growth per year');

	await fireEvent.input(growth, { target: { value: '' } });
	// Each load asks for the picked years and for the most, to pan through.
	const picked = () =>
		calls.filter(
			(c) => c.cmd === 'projection_screen' && (c.args as { range: string }).range === '5'
		);
	await vi.waitFor(() => expect(picked()).toHaveLength(2));
	expect(calls.at(-1)?.args).toMatchObject({ typed: { growth: '6' } });
	await fireEvent.change(growth);
	expect(growth).toHaveValue('6');
	expect(calls.some((c) => c.cmd === 'save_projection')).toBe(false);

	// An emptied target is removed once the field is left.
	const target = screen.getByLabelText('Target');
	await fireEvent.input(target, { target: { value: '' } });
	await fireEvent.change(target);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_projection',
			args: { input: { ...shown.input, target: '' }, shown: shown.input, currency: 'CAD' }
		})
	);
});
