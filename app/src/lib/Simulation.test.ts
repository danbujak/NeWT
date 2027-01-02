import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Simulation from './Simulation.svelte';
import type { PastLine, SimulationRun, SimulationScreen } from './bindings.ts';
import { simulationData, simulationTop } from './charts.ts';
import { runs } from './simulation.svelte.ts';
import { fakeCore, noSimulation } from './testing.ts';

vi.mock('./echarts.ts', () => ({
	createChart: () => ({
		setOption: () => {},
		resize: () => {},
		dispose: () => {},
		onClick: () => {},
		onZoom: () => {},
		getZoom: () => null,
		setZoom: () => {},
		setEnds: () => {}
	})
}));

afterEach(() => {
	clearMocks();
	localStorage.clear();
	for (const id of Object.keys(runs)) delete runs[id];
});

const shown: SimulationScreen = {
	...noSimulation,
	plans: [{ id: 'p1', name: 'Early' }],
	plan: { ...noSimulation.plan, id: 'p1', name: 'Early', retire_age: '50', must: '40,000' },
	missing: null,
	stamp: 'a',
	classes: [
		{ id: 'c1', name: 'Equities', parent: null, today: '$500', behaves: 'us_stocks' },
		{ id: 'c2', name: 'US equity', parent: 'Equities', today: '$300', behaves: '' }
	],
	choices: [
		{ value: 'us_stocks', name: 'US stocks' },
		{ value: 'gold', name: 'Gold' }
	]
};

const past = (year: number, ends: string): PastLine => ({
	year,
	ends,
	covers: null,
	values: ['100', '200']
});

const ran: SimulationRun = {
	stamp: 'a',
	plan_name: 'Early',
	last_age: 52,
	age: 48,
	retire_age: 50,
	runs: '10,000',
	chance: '90%',
	chance_without_cuts: '82%',
	past_lasted: 59,
	past_lasted_without_cuts: 49,
	past_total: 59,
	cuts_on: true,
	cut_years: 11,
	longest_cut: 6,
	out_at: 84,
	good: ['100', '200', '300', '400', '9000'],
	typical: ['100', '150', '200', '250', '300'],
	bad: ['100', '90', '80', '70', '60'],
	best: past(1982, '$17.6M left'),
	middle: past(1960, '$3.3M left'),
	tenth: past(1939, '$1.5M left'),
	worst: past(1937, 'runs out at 84'),
	years: [past(1937, 'runs out at 84'), past(1966, '$1.2M left')],
	pick: 1966,
	spending: ['$50,000'],
	grid: [{ age: 50, cells: [{ chance: '90%', tone: 'good', here: true }] }],
	keep: {
		plan_id: 'p1',
		plan_name: 'Early',
		savings: '800',
		currency: 'CAD',
		chance: '0.9',
		chance_without_cuts: '0.82'
	}
};

test('saves a field on leaving it', async () => {
	const calls = fakeCore({ simulation_screen: shown, save_retirement_plan: 'p1' });
	render(Simulation, { version: 0 });
	const age = await screen.findByLabelText('Retire at age');
	await fireEvent.input(age, { target: { value: '55' } });
	await fireEvent.change(age);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_retirement_plan',
			args: {
				input: { ...shown.plan, retire_age: '55' },
				shown: shown.plan,
				currency: 'CAD'
			}
		})
	);
});

test('runs only when asked, shows both markets and keeps the result', async () => {
	const calls = fakeCore({
		simulation_screen: shown,
		run_retirement_simulation: ran,
		save_retirement_result: null
	});
	render(Simulation, { version: 0 });
	const run = await screen.findByRole('button', { name: 'Run' });
	expect(calls.some((c) => c.cmd === 'run_retirement_simulation')).toBe(false);
	expect(screen.getByRole('button', { name: 'Save result' })).toBeDisabled();

	await fireEvent.click(run);
	const simulation = screen.getByRole('region', { name: 'Simulation' });
	await vi.waitFor(() => expect(simulation).toHaveTextContent('59 of 59'));
	expect(simulation).toHaveTextContent('of 10,000 runs, the money lasts to 52');
	expect(simulation).toHaveTextContent('6 in a row at most');

	await fireEvent.click(screen.getByRole('button', { name: 'Past markets' }));
	expect(screen.getByRole('list', { name: 'Lines' })).toHaveTextContent('Worst: 1937, runs out at 84');
	expect(screen.getByRole('list', { name: 'Lines' })).toHaveTextContent('$1.2M left');

	await fireEvent.click(screen.getByRole('button', { name: 'Save result' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'save_retirement_result', args: { kept: ran.keep } })
	);
});

test('says when a run is out of date, and what stops a run', async () => {
	runs.p1 = ran;
	fakeCore({ simulation_screen: { ...shown, stamp: 'b' } });
	const first = render(Simulation, { version: 0 });
	expect(await screen.findByText('Changed since this run.')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Save result' })).toBeDisabled();
	first.unmount();

	fakeCore({ simulation_screen: { ...shown, missing: 'Add your birth year.' } });
	render(Simulation, { version: 0 });
	expect(await screen.findByText('Add your birth year.')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Run' })).toBeDisabled();
});

test('asks before deleting a plan or a result', async () => {
	const saved = {
		id: 'r1',
		date: '2 Jan 2027',
		plan: 'Early',
		savings: '$800',
		chance: '90%',
		chance_without_cuts: '82%'
	};
	const calls = fakeCore({
		simulation_screen: { ...shown, saved: [saved] },
		delete_retirement_plan: null,
		delete_retirement_result: null,
		set_class_behaviour: null
	});
	render(Simulation, { version: 0 });
	const plan = await screen.findByRole('region', { name: 'Your plan' });
	await fireEvent.click(within(plan).getByRole('button', { name: 'Delete' }));
	expect(calls.some((c) => c.cmd === 'delete_retirement_plan')).toBe(false);
	await fireEvent.click(within(plan).getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'delete_retirement_plan', args: { id: 'p1' } })
	);

	await fireEvent.click(screen.getByRole('button', { name: 'Delete result of 2 Jan 2027, Early' }));
	expect(calls.some((c) => c.cmd === 'delete_retirement_result')).toBe(false);
	const results = screen.getByRole('table', { name: 'Saved results' });
	await fireEvent.click(within(results).getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'delete_retirement_result', args: { id: 'r1' } })
	);

	await fireEvent.change(screen.getByLabelText('US equity behaves like'), {
		target: { value: 'gold' }
	});
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'set_class_behaviour',
			args: { class: 'c2', behaves: 'gold' }
		})
	);
});

test('the best line does not set the scale alone', () => {
	const lines = simulationData(ran, 'random', 1966);
	// 1.4 times the highest other line, rounded up, rather than the best's 9,000.
	expect(simulationTop(lines, 48, 52)).toBe(450);
	const past = simulationData(ran, 'past', 1966);
	expect(past[0].data).toEqual([
		[48, 100],
		[49, 150],
		[50, 200]
	]);
	expect(past[1].data[0]).toEqual([50, 100]);
});

test('a refused field holds back only itself, and stops Run', async () => {
	const calls = fakeCore({
		simulation_screen: shown,
		save_retirement_plan: (args: Record<string, unknown>) => {
			const input = args.input as { retire_age: string; name: string };
			if (input.retire_age === 'x') throw { field: 'retire_age', message: 'use a whole number' };
			if (!input.name) throw { field: 'name', message: 'must not be empty' };
			return 'p1';
		}
	});
	render(Simulation, { version: 0 });
	const age = await screen.findByLabelText('Retire at age');
	await fireEvent.input(age, { target: { value: 'x' } });
	await fireEvent.change(age);
	expect(await screen.findByText('use a whole number')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Run' })).toBeDisabled();

	const must = screen.getByLabelText('Must-have spending a year');
	await fireEvent.input(must, { target: { value: '50,000' } });
	await fireEvent.change(must);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_retirement_plan',
			args: { input: { ...shown.plan, must: '50,000' }, shown: shown.plan, currency: 'CAD' }
		})
	);

	await fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
	const box = screen.getByRole('form', { name: 'Rename plan' });
	await fireEvent.input(within(box).getByLabelText('Plan name'), { target: { value: '' } });
	await fireEvent.click(within(box).getByRole('button', { name: 'Save' }));
	expect(await within(box).findByText('must not be empty')).toBeInTheDocument();
});
