import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import Goals from './Goals.svelte';
import { fakeCore, goals } from './testing.ts';

afterEach(() => clearMocks());

test('shows each bucket today, the unsorted banner and net worth', async () => {
	fakeCore({ goals_screen: goals });
	render(Goals);
	const table = await screen.findByRole('table', { name: 'Buckets today' });
	const group = within(table).getByText('Investments').closest('tr')!;
	expect(group).toHaveTextContent('67% of net worth');
	expect(group).toHaveTextContent('1,300');
	expect(within(table).getByText('Net worth').closest('tr')).toHaveTextContent('1,950');
	expect(screen.getByRole('status')).toHaveTextContent('1 item is not in a bucket yet');
	expect(screen.getByRole('status')).toHaveTextContent('(650 CAD)');
});

test('moves an item to another bucket', async () => {
	const calls = fakeCore({ goals_screen: goals, set_item_bucket: null });
	render(Goals);
	await fireEvent.change(await screen.findByLabelText('Bucket for Chequing (Example Bank)'), {
		target: { value: 'bkt-home' }
	});
	await screen.findByRole('table', { name: 'Buckets today' });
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
		args: { input: { id: '', name: 'Cash', group: '', description: '' } }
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
