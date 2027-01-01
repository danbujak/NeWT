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
		last_on: '2026-09-30',
		has_balance: true
	},
	{
		id: 'acc-2',
		name: 'Visa',
		number_hint: null,
		institution: null,
		last_on: null,
		has_balance: false
	}
];

async function open() {
	await fireEvent.click(screen.getByRole('button', { name: 'Record snapshot' }));
	return screen.findByRole('group', { name: 'Record snapshot' });
}

test('lists accounts not updated since the last snapshot and offers Record anyway', async () => {
	const calls = fakeCore({ snapshot_check: snapshotCheck({ stale }) });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	expect(calls.find((c) => c.cmd === 'snapshot_check')).toEqual({
		cmd: 'snapshot_check',
		args: { date: '2026-12-20', skip: [], displayCurrency: 'CAD' }
	});
	await vi.waitFor(() =>
		expect(panel).toHaveTextContent('Not updated since the last snapshot (2026-09-30)')
	);
	expect(panel).toHaveTextContent('Chequing (1234) · Example Bank');
	expect(panel.textContent).not.toContain('Visa (');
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

test('Mark N unchanged shows only when the count is above 0', async () => {
	fakeCore({ snapshot_check: snapshotCheck({ stale, unchanged_count: 1 }) });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	expect(await within(panel).findByRole('button', { name: 'Mark 1 unchanged' })).toBeInTheDocument();
	expect(panel).toHaveTextContent("Repeats each last balance, dated 2026-12-20");
});

test('no Mark button when nothing can be marked', async () => {
	fakeCore({ snapshot_check: snapshotCheck({ stale: [stale[1]], unchanged_count: 0 }) });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	await within(panel).findByRole('button', { name: 'Record anyway' });
	expect(within(panel).queryByRole('button', { name: /Mark/ })).toBeNull();
});

test('marking sends the date and skip, shows the refreshed list and Undo, and Undo reverses it', async () => {
	const onchange = vi.fn();
	const onmarked = vi.fn();
	const after = snapshotCheck({ stale: [stale[1]], unchanged_count: 0 });
	const calls = fakeCore({
		snapshot_check: snapshotCheck({ stale, unchanged_count: 1 }),
		mark_unchanged: { entry_ids: ['ent-1'], account_ids: ['acc-1'], check: after },
		undo_mark_unchanged: snapshotCheck({ stale, unchanged_count: 1 })
	});
	render(RecordSnapshot, { date: '2026-12-20', skip: ['acc-9'], onchange, onmarked });
	const panel = await open();
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Mark 1 unchanged' }));

	await vi.waitFor(() => expect(panel).toHaveTextContent('Marked 1 account unchanged.'));
	expect(calls.find((c) => c.cmd === 'mark_unchanged')!.args).toEqual({
		date: '2026-12-20',
		skip: ['acc-9'],
		displayCurrency: 'CAD'
	});
	expect(onmarked).toHaveBeenCalledWith('2026-12-20', ['acc-1']);
	expect(onchange).toHaveBeenCalledTimes(1);
	expect(panel.textContent).not.toContain('Chequing');
	expect(within(panel).getByRole('button', { name: 'Record anyway' })).toBeInTheDocument();

	await fireEvent.click(within(panel).getByRole('button', { name: 'Undo' }));
	await vi.waitFor(() => expect(onmarked).toHaveBeenCalledTimes(2));
	expect(calls.find((c) => c.cmd === 'undo_mark_unchanged')!.args).toEqual({
		date: '2026-12-20',
		entryIds: ['ent-1'],
		skip: ['acc-9'],
		displayCurrency: 'CAD'
	});
	expect(onchange).toHaveBeenCalledTimes(2);
	expect(panel).not.toHaveTextContent('Marked');
	expect(panel).toHaveTextContent('Chequing');
});

test('after Record snapshot the marking Undo is gone', async () => {
	const after = snapshotCheck({ stale: [stale[1]], unchanged_count: 0 });
	fakeCore({
		snapshot_check: snapshotCheck({ stale, unchanged_count: 1 }),
		mark_unchanged: { entry_ids: ['ent-1'], account_ids: ['acc-1'], check: after },
		record_snapshot: { checkin_id: 'c', date: '2026-12-20', created: true, net_worth: amount('1.00') }
	});
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Mark 1 unchanged' }));
	await vi.waitFor(() => expect(panel).toHaveTextContent('Marked 1 account unchanged.'));
	await fireEvent.click(within(panel).getByRole('button', { name: 'Record anyway' }));
	await vi.waitFor(() => expect(panel).toHaveTextContent('Snapshot recorded'));
	expect(panel).not.toHaveTextContent('Marked 1 account');
});

test('a changed skip re-sends the check, and the same ids in another order do not', async () => {
	const calls = fakeCore({ snapshot_check: snapshotCheck({ stale, unchanged_count: 1 }) });
	const { rerender } = render(RecordSnapshot, { date: '2026-12-20', skip: [] });
	await open();
	await vi.waitFor(() => expect(calls.filter((c) => c.cmd === 'snapshot_check')).toHaveLength(1));
	await rerender({ date: '2026-12-20', skip: ['acc-1', 'acc-2'] });
	await vi.waitFor(() => expect(calls.filter((c) => c.cmd === 'snapshot_check')).toHaveLength(2));
	await rerender({ date: '2026-12-20', skip: ['acc-2', 'acc-1'] });
	await new Promise((r) => setTimeout(r, 20));
	expect(calls.filter((c) => c.cmd === 'snapshot_check')).toHaveLength(2);
	expect(calls.at(-1)!.args).toMatchObject({ skip: ['acc-1', 'acc-2'] });
});

const recordedAnswer = {
	checkin_id: 'c',
	date: '2026-12-20',
	created: true,
	net_worth: amount('1.00')
};

test('recording a snapshot then asks where to save the PDF', async () => {
	const calls = fakeCore({
		snapshot_check: snapshotCheck(),
		record_snapshot: recordedAnswer,
		'plugin:dialog|save': '/drive/NeWT snapshot 2026-12-20.pdf',
		export_snapshot_pdf: '/drive/NeWT snapshot 2026-12-20.pdf'
	});
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Record snapshot' }));
	await vi.waitFor(() =>
		expect(panel).toHaveTextContent('PDF saved to /drive/NeWT snapshot 2026-12-20.pdf')
	);
	const order = calls.map((c) => c.cmd);
	expect(order.indexOf('record_snapshot')).toBeLessThan(order.indexOf('plugin:dialog|save'));
	expect(calls.find((c) => c.cmd === 'export_snapshot_pdf')!.args).toEqual({
		path: '/drive/NeWT snapshot 2026-12-20.pdf'
	});
});

test('cancelling the save window keeps the snapshot and saves no PDF', async () => {
	const calls = fakeCore({ snapshot_check: snapshotCheck(), record_snapshot: recordedAnswer });
	render(RecordSnapshot, { date: '2026-12-20' });
	const panel = await open();
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Record snapshot' }));
	await vi.waitFor(() => expect(calls.some((c) => c.cmd === 'plugin:dialog|save')).toBe(true));
	expect(panel).toHaveTextContent('Snapshot recorded');
	expect(panel).not.toHaveTextContent('PDF saved');
	expect(calls.some((c) => c.cmd === 'export_snapshot_pdf')).toBe(false);
});

test('the PDF button saves without recording a snapshot, and says why it failed', async () => {
	const calls = fakeCore({
		'plugin:dialog|save': '/gone/a.pdf',
		export_snapshot_pdf: () => {
			throw { field: null, message: 'could not write /gone/a.pdf' };
		}
	});
	render(RecordSnapshot);
	await fireEvent.click(screen.getByRole('button', { name: 'Save snapshot PDF' }));
	const shown = await screen.findByRole('group', { name: 'Snapshot PDF' });
	expect(within(shown).getByRole('alert')).toHaveTextContent('could not write');
	expect(calls.some((c) => c.cmd === 'record_snapshot')).toBe(false);
	await fireEvent.click(within(shown).getByRole('button', { name: 'Close' }));
	expect(screen.queryByRole('group', { name: 'Snapshot PDF' })).toBeNull();
});
