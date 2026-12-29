import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import HistoryTable from './HistoryTable.svelte';
import { fakeCore, historyCheck, historyScreen } from './testing.ts';

afterEach(() => clearMocks());

const box = (name: string | RegExp) => screen.getByRole('checkbox', { name }) as HTMLInputElement;

test('shows a column per account, a row per date, empty cells, changes and the Snapshot tag', async () => {
	fakeCore({ history_screen: historyScreen });
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	await fireEvent.click(box('Show closed'));
	expect(screen.getByText(/2 dates · 3 accounts/)).toBeInTheDocument();
	const head = screen.getAllByRole('columnheader').map((h) => h.textContent);
	expect(head[1]).toContain('Net worth');
	expect(head[1]).toContain('CAD');
	expect(head[2]).toContain('Chequing');
	expect(head[2]).toContain('Example Bank (1234)');
	expect(head[4]).toContain('closed');
	const newest = screen.getByText('2026-11-01').closest('tr')!;
	expect(within(newest).getAllByRole('checkbox')).toHaveLength(3); // row box + two cells
	expect(screen.queryByLabelText('From')).toBeNull();
	expect(screen.queryByRole('button', { name: 'Show all' })).toBeNull();
	expect(newest).toHaveTextContent('1,000.00');
	// Net worth leads the row, lighter where no snapshot settles the date.
	const total = newest.querySelector('td.total')!;
	expect(total).toHaveTextContent('5,000.00');
	expect(total).toHaveClass('light');
	const oldest = screen.getByText('2026-09-30').closest('tr')!.querySelector('td.total')!;
	expect(oldest).toHaveTextContent('Unavailable');
	expect(oldest).not.toHaveClass('light');
	const changes = [...newest.querySelectorAll('.change')].map((c) => [
		c.className.split(' ')[1],
		c.textContent!.replace(/\s+/g, ' ').trim()
	]);
	expect(changes).toEqual([
		['same', '= no change 0.00'],
		['up', '▲ up +500.00'],
		['down', '▼ down -20.00 CAD']
	]);
	expect(screen.getByText('2026-09-30').closest('tr')!.querySelector('.change')).toBeNull();
	expect(screen.queryByRole('button', { name: /^Select same/ })).toBeNull();
	expect(within(newest).getByTitle('statement')).toBeInTheDocument();
	expect(within(screen.getByText('2026-09-30').closest('tr')!).getByText('Snapshot')).toBeInTheDocument();
	expect(within(screen.getByText('2026-09-30').closest('tr')!).getByText('Notes')).toHaveAttribute(
		'title',
		'a made up History note'
	);
});

test('row, column and cell boxes select, with a partial state; Clear', async () => {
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
});

test('closed accounts are hidden until asked for, and hiding them unselects them', async () => {
	const calls = fakeCore({ history_screen: historyScreen, check_delete_entries: historyCheck });
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	expect(box('Show closed').checked).toBe(false);
	expect(screen.getByText(/2 dates · 2 accounts/)).toBeInTheDocument();
	expect(screen.queryByText('Old savings')).toBeNull();

	// The row box takes only the entries on screen.
	await fireEvent.click(box('Select all entries on 2026-09-30'));
	expect(screen.getByText('1 selected')).toBeInTheDocument();

	await fireEvent.click(box('Show closed'));
	expect(box('Select all entries on 2026-09-30').indeterminate).toBe(true);
	await fireEvent.click(box('Select Old savings on 2026-09-30'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	await screen.findByRole('group', { name: 'Confirm delete' });

	await fireEvent.click(box('Show closed'));
	expect(screen.queryByRole('group', { name: 'Confirm delete' })).toBeNull();
	expect(screen.getByText('1 selected')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	await screen.findByRole('group', { name: 'Confirm delete' });
	expect(calls.filter((c) => c.cmd === 'check_delete_entries').at(-1)?.args).toEqual({
		ids: ['e1'],
		displayCurrency: 'CAD'
	});
});

test('a date with only closed entries is hidden with them', async () => {
	const rows = historyScreen.rows.map((r, i) => (i === 1 ? { ...r, cells: [[], [], r.cells[2]] } : r));
	fakeCore({ history_screen: { ...historyScreen, rows } });
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	expect(screen.queryByText('2026-09-30')).toBeNull();
	expect(screen.getByText(/1 date · 2 accounts/)).toBeInTheDocument();
	await fireEvent.click(box('Show closed'));
	expect(screen.getByText('2026-09-30')).toBeInTheDocument();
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
	await fireEvent.click(box('Show closed'));
	await fireEvent.click(box('Select all entries on 2026-09-30'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	const group = await screen.findByRole('group', { name: 'Confirm delete' });
	expect(group).toHaveTextContent('Delete 2 entries on 1 date from 2 accounts? Other dates are kept.');
	expect(group).toHaveTextContent('1 are in imported snapshots');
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

test('Undo says so when fewer entries came back than were deleted', async () => {
	fakeCore({
		history_screen: historyScreen,
		check_delete_entries: historyCheck,
		delete_entries: ['e1', 'e2'],
		restore_entries: 1
	});
	render(HistoryTable);
	await screen.findByText('2026-11-01');
	await fireEvent.click(box('Show closed'));
	await fireEvent.click(box('Select all entries on 2026-09-30'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Delete 2 entries' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Undo' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('Put back 1 of 2 entries');
});
