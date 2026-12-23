import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Projection from './Projection.svelte';
import type { ProjectionScreen } from './bindings.ts';
import { amount, fakeCore } from './testing.ts';

vi.mock('./echarts.ts', () => ({
	createChart: () => ({ setOption: () => {}, resize: () => {}, dispose: () => {} })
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
