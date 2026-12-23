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

test('shows each bucket today, the unsorted banner and net worth', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals);
	const table = await screen.findByRole('table', { name: 'Buckets this year and next' });
	const group = within(table).getByText('Investments').closest('tr')!;
	expect(group).toHaveTextContent('67% of net worth');
	expect(group).toHaveTextContent('1,300');
	expect(within(table).getByText('Net worth').closest('tr')).toHaveTextContent('1,950');
	expect(screen.getByRole('status')).toHaveTextContent('1 item is not in a bucket yet');
	expect(screen.getByRole('status')).toHaveTextContent('(650 CAD)');
});

test('shows targets, gaps and the years further out', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals);
	const table = await screen.findByRole('table', { name: 'Buckets this year and next' });
	const group = within(table).getByText('Investments').closest('tr')!;
	expect(group).toHaveTextContent('67% of net worth, target 75%');
	expect(within(group).getByText('-200')).toHaveClass('down');
	const further = screen.getByRole('table', { name: 'Further out' });
	expect(within(further).getByText('2028').closest('tr')).toHaveTextContent('1,050');
});

test('edits a year of targets and shows what the core refuses', async () => {
	let fail = false;
	const calls = fakeCore({
		goals_screen: goals,
		save_goal_targets: () => {
			if (fail) throw { field: 'buckets.bkt-home', message: '"x" is not a number' };
			return null;
		}
	});
	render(Goals);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit targets' }));
	const form = screen.getByRole('form', { name: 'Targets for 2026' });
	expect(within(form).getByLabelText('Bonds (Investments)')).toHaveValue('1500');
	await fireEvent.input(within(form).getByLabelText('Home (Property)'), {
		target: { value: '900' }
	});
	expect(within(form).getByLabelText('Net rental income target')).toHaveAccessibleDescription(
		"Rent for the year, minus the rental's costs"
	);
	await fireEvent.input(within(form).getByLabelText('Net rental income actual'), {
		target: { value: '5500' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Save 2026' }));
	expect(await within(form).findByText('Saved.')).toBeInTheDocument();
	expect(calls).toContainEqual({
		cmd: 'save_goal_targets',
		args: {
			form: {
				year: '2026',
				net_worth_target: '',
				rent_target: '6000',
				rent_actual: '5500',
				buckets: [
					{ bucket_id: 'bkt-bonds', target: '1500', actual: '' },
					{ bucket_id: 'bkt-home', target: '900', actual: '' }
				]
			}
		}
	});

	// Typing again takes "Saved." away, and is kept while another year is shown.
	await fireEvent.input(within(form).getByLabelText('Home (Property)'), {
		target: { value: '950' }
	});
	expect(within(form).queryByText('Saved.')).not.toBeInTheDocument();
	await fireEvent.change(screen.getByLabelText('Year'), { target: { value: '2027' } });
	await fireEvent.change(screen.getByLabelText('Year'), { target: { value: '2026' } });
	expect(screen.getByLabelText('Home (Property)')).toHaveValue('950');

	// A year with no bucket targets takes a total.
	await fireEvent.change(screen.getByLabelText('Year'), { target: { value: '2028' } });
	const later = screen.getByRole('form', { name: 'Targets for 2028' });
	expect(within(later).getByLabelText(/Net worth target/)).toHaveValue('3000');
	// Today's rent is asked for this year only.
	expect(within(later).queryByLabelText('Net rental income actual')).not.toBeInTheDocument();

	await fireEvent.input(screen.getByLabelText('Another year'), { target: { value: '2030' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Add year' }));
	const added = screen.getByRole('form', { name: 'Targets for 2030' });
	fail = true;
	await fireEvent.click(within(added).getByRole('button', { name: 'Save 2030' }));
	expect(await within(added).findByRole('alert')).toHaveTextContent('not a number');
});

test('shows finished years and saves their actuals', async () => {
	const calls = fakeCore({ goals_screen: goals, save_goal_targets: null });
	render(Goals);
	const table = await screen.findByRole('table', { name: 'Past years' });
	expect(table).toHaveTextContent('2025');
	expect(table).toHaveTextContent('Your figures');
	const row = within(table).getByText('Bonds').closest('tr')!;
	expect(within(row).getByText('-100')).toHaveClass('down');

	await fireEvent.click(screen.getByRole('button', { name: 'Edit targets' }));
	await fireEvent.input(screen.getByLabelText('Another year'), { target: { value: '2025' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Add year' }));
	await fireEvent.input(screen.getByLabelText('Bonds (Investments) actual'), {
		target: { value: '900' }
	});
	await fireEvent.input(screen.getByLabelText('Net rental income actual'), {
		target: { value: '50' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save 2025' }));
	await screen.findByText('Saved.');
	const sent = calls.find((c) => c.cmd === 'save_goal_targets');
	expect(sent?.args).toMatchObject({
		form: { year: '2025', rent_actual: '50', buckets: [{ actual: '900' }, { actual: '' }] }
	});
});

test('shows the yearly income the buckets would pay', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals);
	const table = await screen.findByRole('table', { name: 'Yearly income' });
	const total = within(table).getByText('Retirement income').closest('tr')!;
	expect(total).toHaveTextContent('6,060');
	expect(within(total).getByText('-1,008')).toHaveClass('down');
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
	await screen.findByRole('table', { name: 'Buckets this year and next' });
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
