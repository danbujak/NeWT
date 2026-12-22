import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import HistoryTable from './HistoryTable.svelte';
import { fakeCore, historyCheck, historyScreen } from './testing.ts';

afterEach(() => clearMocks());

const box = (name: string | RegExp) => screen.getByRole('checkbox', { name }) as HTMLInputElement;

test('shows a column per account, a row per date, empty cells, = marks and the Snapshot tag', async () => {
	fakeCore({ history_screen: historyScreen });
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	expect(screen.getByText('Showing from 2026-01-01', { exact: false })).toBeInTheDocument();
	expect(screen.getByText(/2 dates · 3 accounts/)).toBeInTheDocument();
	const head = screen.getAllByRole('columnheader').map((h) => h.textContent);
	expect(head[1]).toContain('Chequing');
	expect(head[1]).toContain('Example Bank (1234)');
	expect(head[3]).toContain('closed');
	const newest = screen.getByText('2026-11-01').closest('tr')!;
	expect(within(newest).getAllByRole('checkbox')).toHaveLength(3); // row box + two cells
	expect(newest).toHaveTextContent('1,000.00');
	expect(within(newest).getByTitle('Same as previous')).toBeInTheDocument();
	expect(within(newest).getByTitle('Holdings')).toBeInTheDocument();
	expect(within(newest).getByTitle('statement')).toBeInTheDocument();
	expect(within(screen.getByText('2026-09-30').closest('tr')!).getByText('Snapshot')).toBeInTheDocument();
});

test('row, column and cell boxes select, with a partial state; Select same as previous; Clear', async () => {
	fakeCore({ history_screen: historyScreen });
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	expect(screen.getByText('0 selected')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Delete selected' })).toBeDisabled();

	await fireEvent.click(box('Select all entries on 2026-11-01'));
	expect(screen.getByText('2 selected')).toBeInTheDocument();
	await fireEvent.click(box('Select Chequing on 2026-11-01'));
	expect(screen.getByText('1 selected')).toBeInTheDocument();
	expect(box('Select all entries on 2026-11-01').indeterminate).toBe(true);

	await fireEvent.click(screen.getByRole('button', { name: 'Clear selection' }));
	await fireEvent.click(box('Select all entries of Chequing'));
	expect(screen.getByText('2 selected')).toBeInTheDocument();
	await fireEvent.click(box('Select all entries of Chequing'));
	expect(screen.getByText('0 selected')).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Select same as previous' }));
	expect(screen.getByText('1 selected')).toBeInTheDocument();
	expect(box('Select Chequing on 2026-11-01').checked).toBe(true);
});

test('delete confirms with counts and each warning, then offers Undo', async () => {
	const calls = fakeCore({
		history_screen: historyScreen,
		check_delete_entries: historyCheck,
		delete_entries: ['e1', 'e2'],
		restore_entries: 2
	});
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	await fireEvent.click(box('Select all entries on 2026-09-30'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	const group = await screen.findByRole('group', { name: 'Confirm delete' });
	expect(group).toHaveTextContent('Delete 2 entries on 1 date from 2 accounts? Balances on other dates are kept.');
	expect(group).toHaveTextContent('1 belong to snapshots from the import, which stay in place');
	expect(group).toHaveTextContent('changes the net worth of 1 snapshot (2026-09-30)');
	expect(group).toHaveTextContent('Account Old savings would have no balance.');
	expect(calls).toContainEqual({
		cmd: 'check_delete_entries',
		args: { ids: ['e1', 'e2'], displayCurrency: 'CAD' }
	});
	await fireEvent.click(within(group).getByRole('button', { name: 'Delete 2 entries' }));
	const bar = await screen.findByRole('status');
	expect(bar).toHaveTextContent('Deleted 2 entries');
	expect(calls).toContainEqual({ cmd: 'delete_entries', args: { ids: ['e1', 'e2'] } });
	await fireEvent.click(within(bar).getByRole('button', { name: 'Undo' }));
	await new Promise((r) => setTimeout(r, 0));
	expect(calls).toContainEqual({ cmd: 'restore_entries', args: { ids: ['e1', 'e2'] } });
	expect(screen.queryByRole('status')).toBeNull();
});

test('Cancel leaves everything as it was; a refused check shows its message', async () => {
	const calls = fakeCore({
		history_screen: historyScreen,
		check_delete_entries: () => {
			throw { field: null, message: 'this entry no longer exists' };
		}
	});
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	await fireEvent.click(box('Select Chequing on 2026-11-01'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('this entry no longer exists');
	expect(calls.some((c) => c.cmd === 'delete_entries')).toBe(false);
});

test('Show all asks for everything, and the From date asks for that range', async () => {
	const calls = fakeCore({ history_screen: historyScreen });
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	expect(calls[0]).toEqual({ cmd: 'history_screen', args: { from: null, all: false } });
	await fireEvent.click(screen.getByRole('button', { name: 'Show all' }));
	await new Promise((r) => setTimeout(r, 0));
	expect(calls).toContainEqual({ cmd: 'history_screen', args: { from: null, all: true } });
	await fireEvent.input(screen.getByLabelText('From'), { target: { value: '2026-06-01' } });
	await fireEvent.change(screen.getByLabelText('From'));
	await new Promise((r) => setTimeout(r, 0));
	expect(calls).toContainEqual({ cmd: 'history_screen', args: { from: '2026-06-01', all: false } });
});

test('Undo says so when fewer entries came back than were deleted', async () => {
	fakeCore({
		history_screen: historyScreen,
		check_delete_entries: historyCheck,
		delete_entries: ['e1', 'e2'],
		restore_entries: 1
	});
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	await fireEvent.click(box('Select all entries on 2026-09-30'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Delete 2 entries' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Undo' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('Put back 1 of 2 entries');
});
