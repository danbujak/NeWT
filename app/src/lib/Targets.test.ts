import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Targets from './Targets.svelte';
import type { SeriesCard, SeriesScreen } from './bindings.ts';
import { amount, fakeCore, milestones } from './testing.ts';

afterEach(() => clearMocks());

const typed: SeriesCard = {
	id: 's1',
	name: 'Baseline',
	summary: '1 typed point',
	color: 4,
	rows: [{ date: '2025-01-01', value: amount('1,000.00') }],
	form: {
		id: 's1',
		name: 'Baseline',
		points: [{ id: 'p1', date: '2025-01-01', value: '1,000' }],
		plan: null
	}
};
const series: SeriesScreen = { display_currency: 'CAD', series: [typed], note: null };

test('sections with a table start closed, and open on a click', async () => {
	fakeCore({ milestones_screen: milestones, series_screen: series });
	render(Targets);
	const title = await screen.findByRole('button', { name: /Baseline/ });
	expect(title).toHaveAttribute('aria-expanded', 'false');
	expect(screen.queryByRole('table')).not.toBeInTheDocument();
	await fireEvent.click(title);
	expect(screen.getByRole('cell', { name: '1,000.00 CAD' })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: /Net worth milestones/ }));
	expect(screen.getByRole('table', { name: 'Net worth milestones' })).toBeInTheDocument();
});

test('a calculated series shows its formula and no list of values', async () => {
	const plan = { start: '2027-01-01', amount: '1,000', saving: '100', growth: '6', raise: '' };
	const summary = 'From 2027-01-01 with $1,000 · $100 a year · 6% growth';
	const calculated: SeriesCard = {
		...typed,
		name: 'Plan',
		summary,
		rows: [],
		form: { id: 's1', name: 'Plan', points: [], plan }
	};
	fakeCore({ milestones_screen: milestones, series_screen: { ...series, series: [calculated] } });
	render(Targets);
	const section = await screen.findByRole('region', { name: 'Plan' });
	expect(within(section).getByText(summary)).toBeInTheDocument();
	expect(within(section).queryByRole('button', { name: /Plan/ })).not.toBeInTheDocument();
	expect(within(section).queryByRole('table')).not.toBeInTheDocument();
});

test('a typed series is edited and saved', async () => {
	const calls = fakeCore({ milestones_screen: milestones, series_screen: series, save_series: null });
	render(Targets);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit points' }));
	await fireEvent.input(screen.getByLabelText('Value (CAD)'), { target: { value: '2,000' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_series',
			args: {
				input: { ...typed.form, points: [{ ...typed.form.points[0], value: '2,000' }] },
				shown: typed.form,
				currency: 'CAD'
			}
		})
	);
});

test('arriving from Charts opens the form, and a rising series is saved', async () => {
	const calls = fakeCore({ milestones_screen: milestones, series_screen: series, save_series: null });
	render(Targets, { adding: true });
	const form = await screen.findByRole('form', { name: 'New series' });
	await fireEvent.click(within(form).getByRole('radio', { name: /Rising saving/ }));
	const type = (label: string, value: string) =>
		fireEvent.input(within(form).getByLabelText(label), { target: { value } });
	await type('Name', 'Stretch');
	await type('Start date', '2027-01-01');
	await type('Starting amount (CAD)', '500,000');
	await type('Saving per year', '40,000');
	await type('Growth per year', '6');
	await type('Saving goes up each year by', '5');
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_series',
			args: {
				input: {
					id: '',
					name: 'Stretch',
					points: [],
					plan: {
						start: '2027-01-01',
						amount: '500,000',
						saving: '40,000',
						growth: '6',
						raise: '5'
					}
				},
				shown: { id: '', name: '', points: [{ id: '', date: '', value: '' }], plan: null },
				currency: 'CAD'
			}
		})
	);
});
