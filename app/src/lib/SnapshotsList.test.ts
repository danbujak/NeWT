import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import SnapshotsList from './SnapshotsList.svelte';
import { fakeCore, noSnapshots, snapshotsScreen, snapshotCheck } from './testing.ts';
import { updateMode, startUpdate, endUpdate } from './updateMode.svelte.ts';

afterEach(() => clearMocks());

const rowOf = async (date: string) => (await screen.findByText(date)).closest('tr')!;

test('lists snapshots newest first with net worth, change, notes and the import label', async () => {
	fakeCore({ snapshots_screen: snapshotsScreen });
	render(SnapshotsList);
	const newest = await rowOf('2026-12-01');
	expect(newest).toHaveTextContent('302,550.00');
	expect(screen.getByRole('columnheader', { name: 'Net worth (CAD)' })).toBeInTheDocument();
	expect(newest).toHaveTextContent('+250.00');
	expect(newest).toHaveTextContent('year end');
	for (const name of ['Cash', 'Investment', 'Loans & cards'])
		expect(screen.getByRole('columnheader', { name })).toBeInTheDocument();
	const cells = within(newest).getAllByRole('cell');
	expect(cells.slice(8, 11).map((c) => c.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
		'▼ -100.00',
		'▲ +300.00',
		'▲ +50.00'
	]);
	expect(cells.slice(8, 10).map((c) => c.className.split(' ')[1])).toEqual(['down', 'up']);
	expect(cells.at(-1)).toHaveTextContent('year end');
	expect(screen.getAllByRole('columnheader').at(-1)).toHaveTextContent('Notes');
	expect(cells.slice(1, 6).map((c) => c.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
		'▲ +120.00',
		'▲ +1,500.00',
		'▲ +8.5%',
		'▲ +95.00',
		'▼ -40.00'
	]);
	expect(within(newest).getByText('Notes')).toHaveAttribute('title', 'a made up History note');
	expect(newest).not.toHaveTextContent('Imported');
	expect(newest).not.toHaveClass('year-end');
	expect(await rowOf('2026-06-30')).toHaveClass('year-end');
	expect(within(await rowOf('2026-09-30')).getByText('Imported')).toHaveAttribute(
		'title',
		'From the import · 2 balances'
	);
	expect(await rowOf('2026-06-30')).toHaveTextContent('No rate');
	expect(screen.getByText(/rate is missing: USD to CAD/)).toBeInTheDocument();
	const dates = screen
		.getAllByRole('row')
		.slice(1)
		.map((r) => r.textContent);
	expect(dates[0]).toContain('2026-12-01');
	expect(dates[2]).toContain('2026-06-30');
});

test('editing an imported snapshot locks its date and sends the notes', async () => {
	const calls = fakeCore({
		snapshots_screen: snapshotsScreen,
		update_snapshot: snapshotsScreen
	});
	render(SnapshotsList);
	await fireEvent.click(within(await rowOf('2026-09-30')).getByRole('button', { name: 'Edit' }));
	const form = screen.getByRole('form', { name: 'Edit snapshot' });
	expect(within(form).getByLabelText('Date')).toHaveAttribute('readonly');
	expect(within(form).getByText('Its date comes from the import')).toBeInTheDocument();
	await fireEvent.input(within(form).getByLabelText('Notes'), {
		target: { value: 'checked' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await screen.findByText('2026-12-01');
	expect(calls).toContainEqual({
		cmd: 'update_snapshot',
		args: {
			input: { id: 'ck2', date: '2026-09-30', notes: 'checked' },
			displayCurrency: 'CAD'
		}
	});
	expect(screen.queryByRole('form', { name: 'Edit snapshot' })).toBeNull();
});

test('a recorded snapshot can change its date, and a refused date shows beside the date', async () => {
	const calls = fakeCore({
		snapshots_screen: snapshotsScreen,
		update_snapshot: () => {
			throw {
				field: 'date',
				message: 'A snapshot is already recorded on 2026-09-30'
			};
		}
	});
	render(SnapshotsList);
	await fireEvent.click(within(await rowOf('2026-12-01')).getByRole('button', { name: 'Edit' }));
	const form = screen.getByRole('form', { name: 'Edit snapshot' });
	const date = within(form).getByLabelText('Date');
	expect(date).not.toHaveAttribute('readonly');
	await fireEvent.input(date, { target: { value: '2026-09-30' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	expect(await within(form).findByRole('alert')).toHaveTextContent(
		'already recorded on 2026-09-30'
	);
	expect(calls).toContainEqual({
		cmd: 'update_snapshot',
		args: {
			input: { id: 'ck3', date: '2026-09-30', notes: 'year end' },
			displayCurrency: 'CAD'
		}
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Cancel' }));
	expect(screen.queryByRole('form', { name: 'Edit snapshot' })).toBeNull();
});

test('delete asks in the row, Cancel sends nothing and Delete sends the id', async () => {
	const calls = fakeCore({
		snapshots_screen: snapshotsScreen,
		delete_snapshot: {
			...snapshotsScreen,
			rows: snapshotsScreen.rows.slice(1)
		}
	});
	render(SnapshotsList);
	await fireEvent.click(within(await rowOf('2026-12-01')).getByRole('button', { name: 'Delete' }));
	let row = screen.getByRole('row', { name: 'Confirm delete' });
	expect(row).toHaveTextContent('Delete the snapshot of 2026-12-01?');
	expect(row).toHaveTextContent('Balances are kept.');
	expect(row).not.toHaveTextContent('import again');
	await fireEvent.click(within(row).getByRole('button', { name: 'Cancel' }));
	expect(calls.some((c) => c.cmd === 'delete_snapshot')).toBe(false);

	await fireEvent.click(within(await rowOf('2026-12-01')).getByRole('button', { name: 'Delete' }));
	row = screen.getByRole('row', { name: 'Confirm delete' });
	await fireEvent.click(within(row).getByRole('button', { name: 'Delete' }));
	await screen.findByText('2026-09-30');
	expect(screen.queryByText('2026-12-01')).toBeNull();
	expect(calls).toContainEqual({
		cmd: 'delete_snapshot',
		args: { id: 'ck3', displayCurrency: 'CAD' }
	});
});

test('deleting an imported snapshot says the import brings it back', async () => {
	fakeCore({ snapshots_screen: snapshotsScreen });
	render(SnapshotsList);
	await fireEvent.click(within(await rowOf('2026-09-30')).getByRole('button', { name: 'Delete' }));
	expect(screen.getByRole('row', { name: 'Confirm delete' })).toHaveTextContent(
		'Importing again restores it.'
	);
});

test('shows the empty state', async () => {
	fakeCore({ snapshots_screen: noSnapshots });
	render(SnapshotsList);
	expect(
		await screen.findByText('No snapshots yet.')
	).toBeInTheDocument();
});

test('each row with an older snapshot links to why it changed', async () => {
	fakeCore({ snapshots_screen: snapshotsScreen });
	render(SnapshotsList);
	const newest = await rowOf('2026-12-01');
	expect(within(newest).getByRole('link', { name: 'Why it changed by 2026-12-01' })).toHaveAttribute(
		'href',
		'/why?from=2026-09-30&to=2026-12-01'
	);
	expect(within(await rowOf('2026-06-30')).queryByRole('link')).not.toBeInTheDocument();
});

test('the growth chart shows one figure at a time', async () => {
	fakeCore({ snapshots_screen: snapshotsScreen });
	render(SnapshotsList);
	expect(await screen.findByRole('img', { name: 'YoY % at each snapshot' })).toBeInTheDocument();
	const choice = within(screen.getByRole('group', { name: 'Growth figure' }));
	await fireEvent.click(choice.getByRole('button', { name: 'Current monthly' }));
	expect(screen.getByRole('img', { name: 'Current monthly at each snapshot' })).toBeInTheDocument();
});

test('a row’s PDF asks where to save that snapshot', async () => {
	const calls = fakeCore({
		snapshots_screen: snapshotsScreen,
		snapshot_pdf_suggestion: 'NeWT snapshot 2026-09-30.pdf',
		'plugin:dialog|save': '/drive/old.pdf',
		export_snapshot_pdf: '/drive/old.pdf'
	});
	render(SnapshotsList);
	await fireEvent.click(
		within(await rowOf('2026-09-30')).getByRole('button', { name: 'PDF of 2026-09-30' })
	);
	expect(await screen.findByText('PDF saved to /drive/old.pdf')).toBeInTheDocument();
	expect(calls.find((c) => c.cmd === 'snapshot_pdf_suggestion')?.args).toEqual({
		date: '2026-09-30'
	});
	expect(calls.find((c) => c.cmd === 'export_snapshot_pdf')?.args).toEqual({
		path: '/drive/old.pdf',
		date: '2026-09-30'
	});
});

test('a cancelled save window saves no PDF, and a failure says why', async () => {
	let path: string | null = null;
	const calls = fakeCore({
		snapshots_screen: snapshotsScreen,
		snapshot_pdf_suggestion: 'a.pdf',
		'plugin:dialog|save': () => path,
		export_snapshot_pdf: () => {
			throw { field: null, message: 'could not write /gone/a.pdf' };
		}
	});
	render(SnapshotsList);
	const button = within(await rowOf('2026-09-30')).getByRole('button', {
		name: 'PDF of 2026-09-30'
	});
	await fireEvent.click(button);
	await vi.waitFor(() => expect(button).toBeEnabled());
	expect(calls.some((c) => c.cmd === 'export_snapshot_pdf')).toBe(false);
	path = '/gone/a.pdf';
	await fireEvent.click(button);
	expect(await screen.findByRole('alert')).toHaveTextContent('could not write /gone/a.pdf');
});

test('Record snapshot is on this screen, and skips amounts typed but not accepted', async () => {
	const calls = fakeCore({ snapshots_screen: snapshotsScreen, snapshot_check: snapshotCheck() });
	startUpdate();
	updateMode.typed['acc-1'] = { value: '5', base: '4', name: 'Example' };
	updateMode.typed['acc-2'] = { value: '4', base: '4', name: 'Example' };
	render(SnapshotsList);
	await fireEvent.click(screen.getByRole('button', { name: 'Record snapshot' }));
	await screen.findByRole('group', { name: 'Record snapshot' });
	expect(calls.find((c) => c.cmd === 'snapshot_check')?.args.skip).toEqual(['acc-1']);
	await fireEvent.keyDown(document.body, { key: 'Escape' });
	expect(screen.queryByRole('group', { name: 'Record snapshot' })).toBeNull();
	endUpdate();
});
