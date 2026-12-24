import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Goals from './Goals.svelte';
import { fakeCore, goals } from './testing.ts';

afterEach(() => clearMocks());

test('Details lists what is in no bucket, and can sort it', async () => {
	const calls = fakeCore({ goals_screen: goals, set_item_bucket: null });
	render(Goals, { open: true });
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

test('shows every milestone and today in one table', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals, { open: true });
	const table = await screen.findByRole('table', { name: 'Milestones' });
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

test('shades passed dates and marks today and the next one', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals, { open: true });
	const table = await screen.findByRole('table', { name: 'Milestones' });
	const head = (text: string) => within(table).getByText(text).closest('th')!;
	expect(head('2025-12-31')).toHaveClass('past');
	expect(head('Today')).toHaveClass('now');
	expect(head('2027-12-31')).toHaveClass('now');
	// A new set dated sooner becomes the next one.
	await fireEvent.click(screen.getByRole('button', { name: 'Add milestone' }));
	await fireEvent.input(screen.getByLabelText('Date'), { target: { value: '2027-06-30' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Add' }));
	expect(screen.getByLabelText('Date of the 2027-06-30 milestone').closest('th')).toHaveClass('now');
	expect(head('2027-12-31')).not.toHaveClass('now');
});

const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
/** Waits for a save to finish: no column is being edited. */
const idle = () =>
	waitFor(() => expect(screen.getByRole('button', { name: 'Edit today' })).toBeEnabled());
const type = (label: string, value: string) =>
	fireEvent.input(screen.getByLabelText(label), { target: { value } });

test('Edit opens one column, and Save sends only that set', async () => {
	let fail = true;
	const calls = fakeCore({
		goals_screen: goals,
		save_goals: () => {
			if (fail) throw { field: 'sets.0.buckets.bkt-home', message: '"x" is not a number' };
			return null;
		}
	});
	render(Goals, { open: true });
	await screen.findByRole('table', { name: 'Milestones' });
	await click('Edit the 2027-12-31 milestone');
	expect(screen.getByLabelText('Bonds target, 2027-12-31')).toHaveValue('1500');
	// The other columns stay as they are.
	expect(screen.queryByLabelText('Bonds target, 2025-12-31')).not.toBeInTheDocument();
	expect(screen.queryByLabelText('Net rental income today')).not.toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Edit the 2025-12-31 milestone' })).toBeDisabled();
	await type('Home target, 2027-12-31', '900');
	await type('Net rental income target, 2027-12-31', '7000');

	await click('Save');
	expect(await screen.findByRole('alert')).toHaveTextContent('2027-12-31, Home: "x" is not');
	fail = false;
	await click('Save');
	await idle();
	expect(calls.filter((c) => c.cmd === 'save_goals').pop()?.args).toMatchObject({
		edit: {
			deleted: [],
			rent_now: '5000',
			sets: [
				{ was: '2027-12-31', rent_target: '7000', buckets: [{ target: '1500' }, { target: '900' }] }
			]
		}
	});
	expect(calls.filter((c) => c.cmd === 'save_goals').pop()?.args).toHaveProperty(
		'edit.sets.length',
		1
	);
});

test('edits a passed set, and today on its own', async () => {
	const calls = fakeCore({ goals_screen: goals, save_goals: null });
	render(Goals, { open: true });
	await screen.findByRole('table', { name: 'Milestones' });
	await click('Edit the 2025-12-31 milestone');
	await type('Bonds actual, 2025-12-31', '950');
	await type('Net rental income actual, 2025-12-31', '40');
	// A set with no bucket targets takes a net worth total.
	await type('Bonds target, 2025-12-31', '');
	await type('Net worth target, 2025-12-31', '1100');
	await click('Save');
	await idle();
	await click('Edit today');
	await type('Net rental income today', '5500');
	await click('Save');
	await idle();
	const sent = calls.filter((c) => c.cmd === 'save_goals').map((c) => c.args);
	expect(sent[0]).toMatchObject({
		edit: {
			rent_now: '5000',
			sets: [
				{
					was: '2025-12-31',
					net_worth_target: '1100',
					rent_actual: '40',
					buckets: [{ target: '', actual: '950' }, { actual: '' }]
				}
			]
		}
	});
	expect(sent[1]).toMatchObject({ edit: { rent_now: '5500', sets: [], deleted: [] } });
});

test('starting to edit a column closes the date form', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals, { open: true });
	await fireEvent.click(await screen.findByRole('button', { name: 'Add milestone' }));
	await click('Edit the 2027-12-31 milestone');
	expect(screen.queryByLabelText('Date')).not.toBeInTheDocument();
});

test('adds a milestone for a picked date', async () => {
	const calls = fakeCore({ goals_screen: goals, save_goals: null });
	render(Goals, { open: true });
	await fireEvent.click(await screen.findByRole('button', { name: 'Add milestone' }));
	await type('Date', '2027-12-31');
	await click('Add');
	expect(screen.getByRole('alert')).toHaveTextContent('already a milestone');
	await type('Date', '2028-06-30');
	await click('Add');
	await type('Bonds target, 2028-06-30', '2000');
	await click('Save');
	await idle();
	expect(calls.find((c) => c.cmd === 'save_goals')?.args).toMatchObject({
		edit: {
			deleted: [],
			sets: [{ was: '', date: '2028-06-30', buckets: [{ target: '2000' }, { target: '' }] }]
		}
	});
});

test('deletes a milestone only after asking', async () => {
	const calls = fakeCore({ goals_screen: goals, save_goals: null });
	render(Goals, { open: true });
	await screen.findByRole('table', { name: 'Milestones' });
	await click('Edit the 2025-12-31 milestone');
	await click('Delete the 2025-12-31 milestone');
	expect(screen.getByText('Delete this milestone?')).toBeInTheDocument();
	await click('Keep');
	expect(calls.some((c) => c.cmd === 'save_goals')).toBe(false);
	await click('Delete the 2025-12-31 milestone');
	await click('Delete');
	await idle();
	expect(calls.find((c) => c.cmd === 'save_goals')?.args).toMatchObject({
		edit: { deleted: ['2025-12-31'], sets: [] }
	});
});

test('Cancel drops what was typed', async () => {
	const calls = fakeCore({ goals_screen: goals });
	render(Goals, { open: true });
	await screen.findByRole('table', { name: 'Milestones' });
	await click('Edit the 2027-12-31 milestone');
	await type('Bonds target, 2027-12-31', '1');
	await click('Cancel');
	await click('Edit the 2027-12-31 milestone');
	expect(screen.getByLabelText('Bonds target, 2027-12-31')).toHaveValue('1500');
	expect(calls.every((c) => c.cmd === 'goals_screen' || c.cmd === 'preview_goals')).toBe(true);
});

test('what is in each bucket starts closed', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals, { open: true });
	const heading = await screen.findByRole('heading', { name: 'What is in each bucket' });
	const section = heading.closest('details')!;
	expect(section).not.toHaveAttribute('open');
	await fireEvent.click(heading);
	expect(section).toHaveAttribute('open');
});

test('sets how a bucket counts and the two rates', async () => {
	const calls = fakeCore({ goals_screen: goals, save_bucket: 'bkt-home', save_goal_rates: null });
	render(Goals, { open: true });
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
	render(Goals, { open: true });
	await fireEvent.change(await screen.findByLabelText('Bucket for Chequing (Example Bank)'), {
		target: { value: 'bkt-home' }
	});
	await screen.findByRole('table', { name: 'Milestones' });
	expect(calls).toContainEqual({
		cmd: 'set_item_bucket',
		args: { kind: 'account', id: 'acc-1', bucketId: 'bkt-home' }
	});
});

test('without buckets it says what one is', async () => {
	fakeCore({
		goals_screen: { ...goals, rows: [], unsorted: null, buckets: [], groups: [] }
	});
	render(Goals, { open: true });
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
	render(Goals, { open: true });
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
	render(Goals, { open: true });
	const select = await screen.findByLabelText('Bucket for Chequing (Example Bank)');
	await fireEvent.change(select, { target: { value: 'bkt-home' } });
	expect(await screen.findByRole('alert')).toHaveTextContent('busy');
	await waitFor(() => expect(select).toHaveValue(''));
});

test('the goals and the buckets are not edited at once', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals, { open: true });
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit buckets' }));
	expect(screen.getByRole('button', { name: 'Edit today' })).toBeDisabled();
	expect(screen.getByRole('button', { name: 'Edit the 2027-12-31 milestone' })).toBeDisabled();
	expect(screen.getByRole('button', { name: 'Add milestone' })).toBeDisabled();
});

test('totals follow what is typed, before saving', async () => {
	const live = structuredClone(goals);
	const at = live.columns.findIndex((c) => c.date === '2027-12-31');
	live.rows.find((r) => r.kind === 'net_worth')!.cells[at].target = '9,876';
	let refused = false;
	const calls = fakeCore({
		goals_screen: goals,
		preview_goals: () => {
			if (refused) throw { field: 'sets.0.buckets.bkt-bonds', message: 'not a number' };
			return live;
		}
	});
	render(Goals, { open: true });
	const table = await screen.findByRole('table', { name: 'Milestones' });
	await click('Edit the 2027-12-31 milestone');
	await type('Bonds target, 2027-12-31', '9000');
	await waitFor(() => expect(rowOf(table, 'Net worth')).toHaveTextContent('9,876'));
	expect(calls.findLast((c) => c.cmd === 'preview_goals')).toMatchObject({
		args: { edit: { sets: [{ date: '2027-12-31' }], deleted: [] } }
	});
	// A half-typed figure keeps the last totals and says nothing.
	refused = true;
	await type('Bonds target, 2027-12-31', '9000x');
	expect(rowOf(table, 'Net worth')).toHaveTextContent('9,876');
	expect(screen.queryByRole('alert')).not.toBeInTheDocument();
	await click('Cancel');
	expect(rowOf(table, 'Net worth')).not.toHaveTextContent('9,876');
	expect(calls.some((c) => c.cmd === 'save_goals')).toBe(false);
});

test('a past column follows the preview, and a missing rate keeps the fields', async () => {
	const live = structuredClone(goals);
	live.columns.find((c) => c.date === '2025-12-31')!.source = 'Snapshot of 2025-12-01';
	let noRate = false;
	fakeCore({
		goals_screen: goals,
		preview_goals: () =>
			noRate ? { ...live, missing_rate: 'No rate', columns: [], rows: [], income: [] } : live
	});
	render(Goals, { open: true });
	const table = await screen.findByRole('table', { name: 'Milestones' });
	await click('Edit the 2025-12-31 milestone');
	await type('Bonds target, 2025-12-31', '9000');
	await waitFor(() => expect(table).toHaveTextContent('Snapshot of 2025-12-01'));
	noRate = true;
	await type('Bonds target, 2025-12-31', '9001');
	expect(screen.getByLabelText('Bonds target, 2025-12-31')).toHaveValue('9001');
	expect(table).toHaveTextContent('Snapshot of 2025-12-01');
});
