import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Projection from './Projection.svelte';
import type { ProjectionScreen } from './bindings.ts';
import { amount, fakeCore } from './testing.ts';

vi.mock('./echarts.ts', () => ({
	createChart: () => ({ setOption: () => {}, resize: () => {}, dispose: () => {}, onClick: () => {} })
}));

afterEach(() => clearMocks());

const shown: ProjectionScreen = {
	display_currency: 'CAD',
	input: {
		target: '5000',
		saving: '100',
		growth: '6',
		plan_year: '',
		plan_amount: '',
		plan_saving: '',
		plan_growth: '',
		birth_year: ''
	},
	today_value: amount('1,000.00'),
	reach_saving: '2040 · age 50',
	reach_coast: 'Not within 100 years',
	note: null,
	chart: null,
	series: []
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
	render(Projection);
	expect(await screen.findByText('2040 · age 50')).toBeInTheDocument();
	expect(screen.getByText('Not within 100 years')).toBeInTheDocument();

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

test('lists a series, switches it off and saves an edit', async () => {
	const form = {
		id: 's1',
		name: 'Baseline',
		points: [{ id: 'p1', date: '2025-01-01', value: '1,000' }]
	};
	const series = {
		id: 's1',
		name: 'Baseline',
		shown: true,
		color: 4,
		rows: [{ date: '2025-01-01', value: amount('1,000.00') }],
		form
	};
	const calls = fakeCore({
		projection_screen: { ...shown, series: [series] },
		show_series: null,
		save_series: null
	});
	render(Projection);
	const chip = await screen.findByRole('button', { name: 'Baseline' });
	expect(screen.getByRole('cell', { name: '1,000.00 CAD' })).toBeInTheDocument();

	await fireEvent.click(chip);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'show_series', args: { id: 's1', shown: false } })
	);

	await fireEvent.click(screen.getByRole('button', { name: 'Edit points' }));
	await fireEvent.input(screen.getByLabelText('Value (CAD)'), { target: { value: '2,000' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_series',
			args: {
				input: { ...form, points: [{ ...form.points[0], value: '2,000' }] },
				shown: form,
				currency: 'CAD'
			}
		})
	);
});
