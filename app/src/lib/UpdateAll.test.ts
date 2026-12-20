import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import UpdateAll from './UpdateAll.svelte';
import type { RateView, RowCheck, RowInput, RowSaved, UpdateRow } from './bindings.ts';
import {
	amount,
	choices,
	fakeCore,
	rowCheck,
	updateAllScreen,
	updateSummary,
	type Call
} from './testing.ts';

afterEach(() => clearMocks());

const chequingRow = updateAllScreen.sections[0].accounts[0];

/** A fake core where nothing needs a fetch and every row reads as unchanged. */
function setup(answers: Record<string, unknown> = {}) {
	return fakeCore({
		update_all_screen: updateAllScreen,
		form_choices: choices,
		rate_view: (args: Record<string, unknown>): RateView => ({
			rate: args.rate as RateView['rate'],
			tag: (args.rate as RateView['rate']).typed ? 'Typed by you' : null,
			needs_fetch: false,
			error: null
		}),
		check_update_row: rowCheck(),
		...answers
	});
}

/** The row the core says changed, with a difference on its first part. */
const changedRow: RowCheck = rowCheck({
	changed: true,
	parts: [{ changed: true, difference: amount('+250.00') }]
});

function saved(over: Partial<UpdateRow> = {}): RowSaved {
	const row: UpdateRow = {
		...chequingRow,
		stale: false,
		last_balance: amount('1,250.00'),
		last_on: '2026-12-20',
		start: {
			...chequingRow.start,
			parts: [{ kind: 'cash', currency: 'CAD', amount: '1250', added: false }]
		},
		...over
	};
	return {
		row,
		summary: { ...updateSummary, updated: 1, net_worth: amount('301,250.00') },
		undo: { entry_id: 'ent-1', previous: null }
	};
}

function lastArgs(calls: Call[], cmd: string) {
	return calls.filter((c) => c.cmd === cmd).at(-1)!.args;
}

test('shows each account by type with its last balance, progress and net worth', async () => {
	const calls = setup();
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	expect(calls[0]).toEqual({
		cmd: 'update_all_screen',
		args: { date: '', displayCurrency: 'CAD' }
	});

	expect(screen.getByRole('region', { name: 'Cash' })).toContainElement(chequing);
	expect(chequing).toHaveTextContent('Last: 1,000.00 CAD');
	expect(chequing).toHaveTextContent('Not updated since 2026-09-30');
	expect(within(chequing).getByLabelText('Cash CAD')).toHaveValue('1000');
	expect(within(chequing).queryByText(/% yours/)).toBeNull();

	const house = screen.getByRole('group', { name: '12 Main St.' });
	expect(within(house).getByRole('button', { name: '50% yours' })).toBeInTheDocument();
	expect(within(house).getByLabelText('Book value CAD')).toHaveValue('400000');

	expect(screen.getByTestId('progress')).toHaveTextContent(
		'0 of 2 accounts updated since 2026-09-30'
	);
	expect(screen.getByTestId('net-worth')).toHaveTextContent('301,000.00 CAD');
	expect(screen.getByTestId('change')).toHaveTextContent('+600.00 CAD');
	expect(within(chequing).getByRole('button', { name: 'Save' })).toBeDisabled();
});

test('typing asks the core to check the row, and shows its difference', async () => {
	const calls = setup({ check_update_row: changedRow });
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const field = within(chequing).getByLabelText('Cash CAD');
	await fireEvent.input(field, { target: { value: '1,250' } });

	await vi.waitFor(() => expect(within(chequing).getByText('+250.00 CAD')).toBeInTheDocument());
	expect(field).toHaveClass('changed');
	const args = lastArgs(calls, 'check_update_row');
	expect((args.row as RowInput).parts[0].amount).toBe('1,250');
	expect(args.date).toBe('2026-12-20');
	await vi.waitFor(() => expect(within(chequing).getByRole('button', { name: 'Save' })).toBeEnabled());
});

test('an error from the check shows beside its field and turns Save off', async () => {
	setup({
		check_update_row: rowCheck({
			changed: true,
			errors: [{ field: 'parts.0.amount', message: '"12k" is not a number' }]
		})
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), {
		target: { value: '12k' }
	});
	await vi.waitFor(() =>
		expect(within(chequing).getByText('"12k" is not a number')).toBeInTheDocument()
	);
	expect(within(chequing).getByLabelText('Cash CAD')).toHaveAttribute('aria-invalid', 'true');
	expect(within(chequing).getByRole('button', { name: 'Save' })).toBeDisabled();
});

test('Save sends the row and the rate, shows Saved and Undo, and Undo unlocks the row', async () => {
	const calls = setup({
		check_update_row: changedRow,
		save_update_row: saved(),
		undo_update_row: { row: chequingRow, summary: updateSummary }
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), {
		target: { value: '1250' }
	});
	const save = within(chequing).getByRole('button', { name: 'Save' });
	await vi.waitFor(() => expect(save).toBeEnabled());
	await fireEvent.click(save);

	await vi.waitFor(() => expect(chequing).toHaveTextContent('Saved'));
	const sent = lastArgs(calls, 'save_update_row');
	expect(sent.date).toBe('2026-12-20');
	expect((sent.row as RowInput).parts[0].amount).toBe('1250');
	expect(sent.rate).toEqual({ rate: '', typed: false, source: '', rate_date: '', for_date: '' });
	expect(within(chequing).getByLabelText('Cash CAD')).toBeDisabled();
	expect(chequing).not.toHaveTextContent('Not updated since');
	expect(screen.getByTestId('progress')).toHaveTextContent('1 of 2 accounts updated');
	expect(screen.getByTestId('net-worth')).toHaveTextContent('301,250.00 CAD');

	await fireEvent.click(within(chequing).getByRole('button', { name: 'Undo' }));
	await vi.waitFor(() => expect(chequing).not.toHaveTextContent('Saved'));
	expect(lastArgs(calls, 'undo_update_row').undo).toEqual({ entry_id: 'ent-1', previous: null });
	expect(within(chequing).getByLabelText('Cash CAD')).toBeEnabled();
	expect(within(chequing).getByLabelText('Cash CAD')).toHaveValue('1000');
	expect(screen.getByTestId('progress')).toHaveTextContent('0 of 2');
});

test('a save the core refuses shows its message on the row, which stays editable', async () => {
	setup({
		check_update_row: changedRow,
		save_update_row: () => {
			throw { field: 'parts', message: 'the account closed on 2026-12-01' };
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), { target: { value: '5' } });
	const save = within(chequing).getByRole('button', { name: 'Save' });
	await vi.waitFor(() => expect(save).toBeEnabled());
	await fireEvent.click(save);
	await vi.waitFor(() =>
		expect(within(chequing).getByText('the account closed on 2026-12-01')).toBeInTheDocument()
	);
	expect(chequing).not.toHaveTextContent('Saved');
	expect(within(chequing).getByLabelText('Cash CAD')).toBeEnabled();
});

const fetchedView: RateView = {
	rate: {
		rate: '1.375',
		typed: false,
		source: 'bank_of_canada',
		rate_date: '2026-12-18',
		for_date: '2026-12-20'
	},
	tag: 'Bank of Canada, 2026-12-18',
	needs_fetch: false,
	error: null
};
const needsFetch = (args: Record<string, unknown>): RateView => ({
	rate: args.rate as RateView['rate'],
	tag: null,
	needs_fetch: true,
	error: null
});

test('fetches the rate when the core says so, and shows its tag', async () => {
	const calls = setup({ rate_view: needsFetch, fetch_update_rate: fetchedView });
	render(UpdateAll);
	await vi.waitFor(() =>
		expect(screen.getByTestId('fx-tag')).toHaveTextContent('Bank of Canada, 2026-12-18')
	);
	expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('1.375');
	expect(calls.filter((c) => c.cmd === 'fetch_update_rate')).toHaveLength(1);
	expect(lastArgs(calls, 'fetch_update_rate').date).toBe('2026-12-20');
});

test('a failed fetch says to type the rate', async () => {
	setup({
		rate_view: needsFetch,
		fetch_update_rate: () => {
			throw {
				field: 'rate',
				message: "couldn't reach the Bank of Canada (offline): type the rate instead"
			};
		}
	});
	render(UpdateAll);
	expect(await screen.findByRole('alert')).toHaveTextContent('type the rate instead');
	expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('');
});

test('a rate typed while the fetch is on its way is kept, and row Save waits for the fetch', async () => {
	let answer: () => void = () => {};
	const calls = setup({
		rate_view: (args: Record<string, unknown>): RateView => {
			const rate = args.rate as RateView['rate'];
			return { rate, tag: rate.typed ? 'Typed by you' : null, needs_fetch: !rate.typed && !rate.rate, error: null };
		},
		check_update_row: changedRow,
		fetch_update_rate: () => new Promise<RateView>((resolve) => (answer = () => resolve(fetchedView)))
	});
	render(UpdateAll);
	await vi.waitFor(() => expect(calls.some((c) => c.cmd === 'fetch_update_rate')).toBe(true));
	const chequing = screen.getByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), { target: { value: '5' } });
	await vi.waitFor(() => expect(calls.some((c) => c.cmd === 'check_update_row')).toBe(true));
	expect(within(chequing).getByRole('button', { name: 'Save' })).toBeDisabled();

	await fireEvent.input(screen.getByLabelText('1 USD in CAD'), { target: { value: '1.40' } });
	answer();
	await vi.waitFor(() => expect(screen.getByTestId('fx-tag')).not.toHaveTextContent('Fetching'));
	expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('1.40');
	expect(screen.getByTestId('fx-tag')).toHaveTextContent('Typed by you');
	await vi.waitFor(() => expect(within(chequing).getByRole('button', { name: 'Save' })).toBeEnabled());
});

test('an added part has its own kind and currency and can be removed; an existing one cannot', async () => {
	const calls = setup();
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	expect(within(chequing).queryByRole('button', { name: 'Remove' })).toBeNull();
	await fireEvent.click(within(chequing).getByRole('button', { name: '+ Add part' }));
	await vi.waitFor(() =>
		expect((lastArgs(calls, 'check_update_row').row as RowInput).parts).toHaveLength(2)
	);
	expect((lastArgs(calls, 'check_update_row').row as RowInput).parts[1]).toEqual({
		kind: 'cash',
		currency: 'USD',
		amount: '0',
		added: true
	});
	expect(within(chequing).getByLabelText('Currency')).toHaveValue('USD');
	await fireEvent.click(within(chequing).getByRole('button', { name: 'Remove' }));
	await vi.waitFor(() =>
		expect((lastArgs(calls, 'check_update_row').row as RowInput).parts).toHaveLength(1)
	);
});

async function changeDate(value: string) {
	const date = screen.getByLabelText('Date');
	await fireEvent.input(date, { target: { value } });
	await fireEvent.change(date);
}

test('changing the date with unsaved values asks first', async () => {
	const calls = setup({ check_update_row: changedRow });
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), { target: { value: '5' } });
	await vi.waitFor(() => expect(within(chequing).getByText('+250.00 CAD')).toBeInTheDocument());

	await changeDate('2026-12-19');
	expect(
		screen.getByText(/Change the date\? Values not yet saved will be cleared\./)
	).toBeInTheDocument();
	expect(calls.filter((c) => c.cmd === 'update_all_screen')).toHaveLength(1);

	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(screen.getByLabelText('Date')).toHaveValue('2026-12-20');
	expect(calls.filter((c) => c.cmd === 'update_all_screen')).toHaveLength(1);

	await changeDate('2026-12-19');
	await fireEvent.click(screen.getByRole('button', { name: 'Change date' }));
	await vi.waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'update_all_screen')).toHaveLength(2)
	);
	expect(lastArgs(calls, 'update_all_screen').date).toBe('2026-12-19');
});

test('changing the date with nothing unsaved reloads at once', async () => {
	const calls = setup();
	render(UpdateAll);
	await screen.findByRole('group', { name: 'Chequing' });
	await changeDate('2026-12-19');
	await vi.waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'update_all_screen')).toHaveLength(2)
	);
	expect(screen.queryByText(/Values not yet saved/)).toBeNull();
});

test('Record snapshot sits in the bottom bar', async () => {
	setup();
	render(UpdateAll);
	await screen.findByRole('group', { name: 'Chequing' });
	expect(screen.getByRole('button', { name: 'Record snapshot' })).toBeInTheDocument();
});

test('the Fetch rate button replaces a typed rate', async () => {
	const calls = setup({ fetch_update_rate: fetchedView });
	render(UpdateAll);
	await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(screen.getByLabelText('1 USD in CAD'), { target: { value: '1.40' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Fetch rate' }));
	await vi.waitFor(() => expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('1.375'));
	expect((lastArgs(calls, 'fetch_update_rate').rate as { typed: boolean }).typed).toBe(false);
});

test('changing the date asks first when a typed amount does not read', async () => {
	setup({
		check_update_row: rowCheck({ errors: [{ field: 'parts.0.amount', message: 'not a number' }] })
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), { target: { value: '1x' } });
	await vi.waitFor(() => expect(within(chequing).getByText('not a number')).toBeInTheDocument());
	await changeDate('2026-12-19');
	expect(screen.getByText(/Values not yet saved will be cleared/)).toBeInTheDocument();
});
