import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import RecordSnapshot from './RecordSnapshot.svelte';
import { amount, fakeCore, snapshotCheck } from './testing.ts';

afterEach(() => clearMocks());

const stale = [
	{
		id: 'acc-1',
		name: 'Chequing',
		number_hint: '1234',
		institution: 'Example Bank',
		last_on: '2026-09-30'
	},
	{ id: 'acc-2', name: 'Visa', number_hint: null, institution: null, last_on: null }
];

async function open() {
	await fireEvent.click(screen.getByRole('button', { name: 'Record snapshot' }));
	return screen.findByRole('group', { name: 'Record snapshot' });
}

test('lists accounts not updated since the last snapshot and offers Record anyway', async () => {
	const calls = fakeCore({ snapshot_check: snapshotCheck({ stale }) });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	expect(calls[0]).toEqual({
		cmd: 'snapshot_check',
		args: { date: '2026-12-20', displayCurrency: 'CAD' }
	});
	await vi.waitFor(() =>
		expect(panel).toHaveTextContent('Not updated since the last snapshot (2026-09-30)')
	);
	expect(panel).toHaveTextContent('Chequing ending 1234 · Example Bank');
	expect(panel.textContent).not.toContain('Visa ending');
	expect(panel).toHaveTextContent('last entry 2026-09-30');
	expect(panel).toHaveTextContent('Visa');
	expect(panel).toHaveTextContent('no entries yet');
	expect(screen.getByTestId('snapshot-net-worth')).toHaveTextContent('301,000.00 CAD');
	expect(within(panel).getByRole('button', { name: 'Record anyway' })).toBeInTheDocument();
});

test('with nothing stale the button says Record snapshot', async () => {
	fakeCore({ snapshot_check: snapshotCheck() });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	expect(await within(panel).findByRole('button', { name: 'Record snapshot' })).toBeInTheDocument();
	expect(panel).not.toHaveTextContent('Not updated');
});

test('an existing snapshot shows a message and no button', async () => {
	fakeCore({ snapshot_check: snapshotCheck({ existing: true }) });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	expect(await within(panel).findByText('A snapshot for 2026-12-20 is already recorded.')).toBeInTheDocument();
	expect(within(panel).queryByRole('button')).toBeNull();
});

test('recording sends the date and rate, shows the result, and Undo deletes it', async () => {
	const onchange = vi.fn();
	const rate = { rate: '1.40', typed: true, source: '', rate_date: '', for_date: '2026-12-20' };
	const calls = fakeCore({
		snapshot_check: snapshotCheck({ stale }),
		record_snapshot: {
			checkin_id: 'chk-1',
			date: '2026-12-20',
			created: true,
			net_worth: amount('301,000.00')
		},
		undo_snapshot: null
	});
	render(RecordSnapshot, { date: '2026-12-20', rate, onchange });
	const panel = await open();
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Record anyway' }));

	await vi.waitFor(() =>
		expect(panel).toHaveTextContent('Snapshot recorded for 2026-12-20: 301,000.00 CAD')
	);
	expect(calls.find((c) => c.cmd === 'record_snapshot')!.args).toEqual({
		date: '2026-12-20',
		rate,
		displayCurrency: 'CAD'
	});
	await vi.waitFor(() => expect(onchange).toHaveBeenCalledTimes(1));

	await fireEvent.click(within(panel).getByRole('button', { name: 'Undo' }));
	await vi.waitFor(() => expect(onchange).toHaveBeenCalledTimes(2));
	expect(calls.find((c) => c.cmd === 'undo_snapshot')!.args).toEqual({ checkinId: 'chk-1' });
	expect(panel).not.toHaveTextContent('Snapshot recorded');
});

test('an error from the core shows in the panel', async () => {
	fakeCore({
		snapshot_check: snapshotCheck({ stale: [] }),
		record_snapshot: () => {
			throw { field: null, message: 'no USD to CAD rate on or before 2026-12-20: fetch or type it first' };
		}
	});
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Record snapshot' }));
	expect(await within(panel).findByRole('alert')).toHaveTextContent('no USD to CAD rate');
});
