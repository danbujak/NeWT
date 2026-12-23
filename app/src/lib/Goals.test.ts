import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Goals from './Goals.svelte';
import { fakeCore, goals } from './testing.ts';

afterEach(() => clearMocks());

test('Details lists what is in no bucket, and can sort it', async () => {
	const calls = fakeCore({ goals_screen: goals, set_item_bucket: null });
	render(Goals);
	const button = await screen.findByRole('button', { name: 'Details…' });
	expect(screen.queryByRole('table', { name: 'Not in a bucket yet' })).not.toBeInTheDocument();
	await fireEvent.click(button);
	const table = screen.getByRole('table', { name: 'Not in a bucket yet' });
	expect(table).toHaveTextContent('Chequing');
	expect(table).toHaveTextContent('650');
	expect(table).not.toHaveTextContent('Example Fund');
	await fireEvent.change(screen.getByLabelText('Sort Chequing (Example Bank)'), {
		target: { value: 'bkt-bonds' }
	});
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'set_item_bucket',
			args: { kind: 'account', id: 'acc-1', bucketId: 'bkt-bonds' }
		})
	);
});

const rowOf = (table: HTMLElement, label: string) =>
	within(table).getByText(label).closest('tr')!;

test('shows every goal set and today in one table', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals);
	const table = await screen.findByRole('table', { name: 'Goals' });
	expect(table).toHaveTextContent('2025-12-31');
	expect(table).toHaveTextContent('Your figures');
	expect(table).toHaveTextContent('2027-12-31');
	const group = rowOf(table, 'Investments');
	expect(group).toHaveTextContent('67% of net worth');
	expect(group).toHaveTextContent('75%');
	expect(within(group).getByText('-200')).toHaveClass('down');
	expect(rowOf(table, 'Net worth')).toHaveTextContent('1,950');
	const total = rowOf(table, 'Retirement income');
	expect(within(total).getByText('-1,008')).toHaveClass('down');
	expect(screen.getByRole('status')).toHaveTextContent('1 item is not in a bucket yet');
	expect(screen.getByRole('status')).toHaveTextContent('(650 CAD)');
});

test('edits any typed cell in place and saves them together', async () => {
	let fail = true;
	const calls = fakeCore({
		goals_screen: goals,
		save_goals: () => {
			if (fail) throw { field: 'sets.1.buckets.bkt-home', message: '"x" is not a number' };
			return null;
		}
	});
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
	const type = (label: string, value: string) =>
		fireEvent.input(screen.getByLabelText(label), { target: { value } });
	expect(screen.getByLabelText('Bonds target, 2027-12-31')).toHaveValue('1500');
	await type('Home target, 2027-12-31', '900');
	await type('Bonds actual, 2025-12-31', '950');
	await type('Net rental income actual, 2025-12-31', '40');
	await type('Net rental income target, 2027-12-31', '7000');
	await type('Net rental income today', '5500');
	// A set with no bucket targets takes a net worth total.
	expect(screen.queryByLabelText('Net worth target, 2027-12-31')).not.toBeInTheDocument();
	await type('Bonds target, 2025-12-31', '');
	await type('Net worth target, 2025-12-31', '1100');

	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('2027-12-31, Home: "x" is not');
	fail = false;
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await screen.findByRole('button', { name: 'Edit' });
	const sent = calls.filter((c) => c.cmd === 'save_goals').pop();
	expect(sent?.args).toMatchObject({
		edit: {
			deleted: [],
			rent_now: '5500',
			sets: [
				{
					was: '2025-12-31',
					net_worth_target: '1100',
					rent_actual: '40',
					buckets: [{ target: '', actual: '950' }, { actual: '' }]
				},
				{ was: '2027-12-31', rent_target: '7000', buckets: [{ target: '1500' }, { target: '900' }] }
			]
		}
	});
});

test('adds a goal set for a picked date and deletes one', async () => {
	const calls = fakeCore({ goals_screen: goals, save_goals: null });
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Add goal set' }));
	const date = () => screen.getByLabelText('Date');
	await fireEvent.input(date(), { target: { value: '2027-12-31' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Add' }));
	expect(screen.getByRole('alert')).toHaveTextContent('already a goal set');
	await fireEvent.input(date(), { target: { value: '2028-06-30' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Add' }));
	await fireEvent.input(screen.getByLabelText('Bonds target, 2028-06-30'), {
		target: { value: '2000' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Delete the 2025-12-31 goal set' }));
	expect(screen.getByText(/Save deletes the goal set for 2025-12-31/)).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await screen.findByRole('button', { name: 'Edit' });
	expect(calls.find((c) => c.cmd === 'save_goals')?.args).toMatchObject({
		edit: {
			deleted: ['2025-12-31'],
			sets: [
				{ was: '2027-12-31', date: '2027-12-31' },
				{ was: '', date: '2028-06-30', buckets: [{ target: '2000' }, { target: '' }] }
			]
		}
	});
});

test('Cancel drops what was typed', async () => {
	const calls = fakeCore({ goals_screen: goals });
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
	await fireEvent.input(screen.getByLabelText('Bonds target, 2027-12-31'), {
		target: { value: '1' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
	expect(screen.getByLabelText('Bonds target, 2027-12-31')).toHaveValue('1500');
	expect(calls.every((c) => c.cmd === 'goals_screen')).toBe(true);
});

test('sets how a bucket counts and the two rates', async () => {
	const calls = fakeCore({ goals_screen: goals, save_bucket: 'bkt-home', save_goal_rates: null });
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit buckets' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Home' }));
	const edit = screen.getByRole('form', { name: 'Edit bucket' });
	await fireEvent.change(within(edit).getByLabelText('Retirement income'), {
		target: { value: 'income' }
	});
	await fireEvent.click(within(edit).getByRole('button', { name: 'Save' }));
	await waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_bucket',
			args: {
				input: {
					id: 'bkt-home',
					name: 'Home',
					group: 'Property',
					description: '',
					income: 'income'
				}
			}
		})
	);
	const rates = screen.getByRole('form', { name: 'Rates' });
	await fireEvent.input(within(rates).getByLabelText('Income investments (% a year)'), {
		target: { value: '5.5' }
	});
	await fireEvent.click(within(rates).getByRole('button', { name: 'Save rates' }));
	expect(await within(rates).findByText('Saved.')).toBeInTheDocument();
	expect(calls).toContainEqual({
		cmd: 'save_goal_rates',
		args: { input: { income: '5.5', withdrawal: '4' } }
	});
});

test('moves an item to another bucket', async () => {
	const calls = fakeCore({ goals_screen: goals, set_item_bucket: null });
	render(Goals);
	await fireEvent.change(await screen.findByLabelText('Bucket for Chequing (Example Bank)'), {
		target: { value: 'bkt-home' }
	});
	await screen.findByRole('table', { name: 'Goals' });
	expect(calls).toContainEqual({
		cmd: 'set_item_bucket',
		args: { kind: 'account', id: 'acc-1', bucketId: 'bkt-home' }
	});
});

test('without buckets it says what one is', async () => {
	fakeCore({
		goals_screen: { ...goals, rows: [], unsorted: null, buckets: [], groups: [] }
	});
	render(Goals);
	expect(await screen.findByText('No buckets yet')).toBeInTheDocument();
});

test('adds, reorders and deletes buckets, showing a duplicate name by the name', async () => {
	let saved = 0;
	const calls = fakeCore({
		goals_screen: goals,
		save_bucket: () => {
			saved += 1;
			if (saved > 1) throw { field: 'name', message: 'there is already a bucket called "Cash"' };
			return 'bkt-new';
		},
		move_bucket: null,
		delete_bucket: null
	});
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit buckets' }));
	const form = screen.getByRole('form', { name: 'Add a bucket' });
	const add = async () => {
		await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Cash' } });
		await fireEvent.click(within(form).getByRole('button', { name: 'Add bucket' }));
	};
	await add();
	// The form empties once the save has finished.
	await waitFor(() => expect(within(form).getByLabelText('Name')).toHaveValue(''));
	expect(calls).toContainEqual({
		cmd: 'save_bucket',
		args: { input: { id: '', name: 'Cash', group: '', description: '', income: 'none' } }
	});
	await add();
	expect(await within(form).findByRole('alert')).toHaveTextContent('already a bucket');

	await fireEvent.click(screen.getByRole('button', { name: 'Move Home up' }));
	expect(calls).toContainEqual({ cmd: 'move_bucket', args: { id: 'bkt-home', direction: 'up' } });

	await fireEvent.click(screen.getByRole('button', { name: 'Delete Bonds' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	expect(calls).toContainEqual({ cmd: 'delete_bucket', args: { id: 'bkt-bonds' } });
});

test('a failed move shows the bucket the item is still in', async () => {
	fakeCore({
		goals_screen: goals,
		set_item_bucket: () => {
			throw { field: null, message: 'the database is busy' };
		}
	});
	render(Goals);
	const select = await screen.findByLabelText('Bucket for Chequing (Example Bank)');
	await fireEvent.change(select, { target: { value: 'bkt-home' } });
	expect(await screen.findByRole('alert')).toHaveTextContent('busy');
	await waitFor(() => expect(select).toHaveValue(''));
});

test('the goals and the buckets are not edited at once', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit buckets' }));
	expect(screen.getByRole('button', { name: 'Edit' })).toBeDisabled();
	expect(screen.getByRole('button', { name: 'Add goal set' })).toBeDisabled();
});
