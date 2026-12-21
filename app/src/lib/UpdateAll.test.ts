import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import UpdateAll from './UpdateAll.svelte';
import type { RateView, RowCheck, RowInput, RowSaved, UpdateRow } from './bindings.ts';
import {
	amount,
	choices,
	fakeCore,
	holdingsScreen,
	pasteLine,
	pasteReview,
	rowCheck,
	securityChoices,
	snapshotCheck,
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
		security_choices: securityChoices,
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
	await vi.waitFor(() =>
		expect(within(chequing).getByRole('button', { name: 'Save' })).toBeEnabled()
	);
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
			return {
				rate,
				tag: rate.typed ? 'Typed by you' : null,
				needs_fetch: !rate.typed && !rate.rate,
				error: null
			};
		},
		check_update_row: changedRow,
		fetch_update_rate: () =>
			new Promise<RateView>((resolve) => (answer = () => resolve(fetchedView)))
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
	await vi.waitFor(() =>
		expect(within(chequing).getByRole('button', { name: 'Save' })).toBeEnabled()
	);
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

const unchangedButton = (group: HTMLElement) =>
	within(group).queryByRole('button', { name: 'Balance unchanged' });

test('Balance unchanged shows on an offered row only', async () => {
	setup();
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const house = screen.getByRole('group', { name: '12 Main St.' });
	expect(unchangedButton(chequing)).toBeInTheDocument();
	expect(unchangedButton(house)).toBeNull();
});

test('Balance unchanged hides while a typed value is changed or being checked, and returns when it reads as unchanged', async () => {
	let answer: RowCheck | Promise<RowCheck> = changedRow;
	setup({ check_update_row: () => answer });
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const field = within(chequing).getByLabelText('Cash CAD');

	// A check that hasn't answered yet: hidden.
	let release: (c: RowCheck) => void = () => {};
	answer = new Promise<RowCheck>((resolve) => (release = resolve));
	await fireEvent.input(field, { target: { value: '1,250' } });
	expect(unchangedButton(chequing)).toBeNull();
	release(changedRow);
	await vi.waitFor(() => expect(within(chequing).getByText('+250.00 CAD')).toBeInTheDocument());
	expect(unchangedButton(chequing)).toBeNull();

	answer = rowCheck();
	await fireEvent.input(field, { target: { value: '1000' } });
	await vi.waitFor(() => expect(unchangedButton(chequing)).toBeInTheDocument());

	// An older unchanged answer must not show the button while a newer check is pending.
	answer = new Promise<RowCheck>((resolve) => (release = resolve));
	await fireEvent.input(field, { target: { value: '1,300' } });
	expect(unchangedButton(chequing)).toBeNull();
	release(changedRow);
	await vi.waitFor(() => expect(within(chequing).getByText('+250.00 CAD')).toBeInTheDocument());
	expect(unchangedButton(chequing)).toBeNull();
});

test('Balance unchanged sends the date and account, shows Saved and Undo, and Undo removes it', async () => {
	const calls = setup({
		save_unchanged_row: saved(),
		undo_update_row: { row: chequingRow, summary: updateSummary }
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.click(unchangedButton(chequing)!);

	await vi.waitFor(() => expect(chequing).toHaveTextContent('Saved'));
	expect(lastArgs(calls, 'save_unchanged_row')).toEqual({
		date: '2026-12-20',
		accountId: 'acc-chequing',
		displayCurrency: 'CAD'
	});
	expect(calls.some((c) => c.cmd === 'save_update_row')).toBe(false);
	expect(screen.getByTestId('progress')).toHaveTextContent('1 of 2 accounts updated');
	expect(unchangedButton(chequing)).toBeNull();

	await fireEvent.click(within(chequing).getByRole('button', { name: 'Undo' }));
	await vi.waitFor(() => expect(chequing).not.toHaveTextContent('Saved'));
	expect(lastArgs(calls, 'undo_update_row').undo).toEqual({ entry_id: 'ent-1', previous: null });
	expect(unchangedButton(chequing)).toBeInTheDocument();
});

test('a Balance unchanged the core refuses shows its message and the row stays editable', async () => {
	setup({
		save_unchanged_row: () => {
			throw { field: null, message: 'already updated since the last snapshot' };
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.click(unchangedButton(chequing)!);
	await vi.waitFor(() =>
		expect(
			within(chequing).getByText('already updated since the last snapshot')
		).toBeInTheDocument()
	);
	expect(chequing).not.toHaveTextContent('Saved');
	expect(within(chequing).getByLabelText('Cash CAD')).toBeEnabled();
});

test('after Record snapshot the button follows the fresh offer_unchanged', async () => {
	let loaded = 0;
	const fresh = structuredClone(updateAllScreen);
	fresh.sections[0].accounts[0].offer_unchanged = false;
	fresh.sections[1].accounts[0].offer_unchanged = true;
	setup({
		update_all_screen: () => (loaded++ === 0 ? updateAllScreen : fresh),
		snapshot_check: snapshotCheck(),
		record_snapshot: {
			checkin_id: 'chk-1',
			date: '2026-12-20',
			created: true,
			net_worth: amount('301,000.00')
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const house = screen.getByRole('group', { name: '12 Main St.' });
	expect(unchangedButton(chequing)).toBeInTheDocument();
	expect(unchangedButton(house)).toBeNull();

	await fireEvent.click(screen.getByRole('button', { name: 'Record snapshot' }));
	const panel = await screen.findByRole('group', { name: 'Record snapshot' });
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Record snapshot' }));
	await vi.waitFor(() => expect(unchangedButton(house)).toBeInTheDocument());
	expect(unchangedButton(chequing)).toBeNull();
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

test('a row shows the last 4 digits when the account has them', async () => {
	setup();
	render(UpdateAll);
	const row = await screen.findByRole('group', { name: 'Chequing' });
	expect(row).toHaveTextContent('Chequing (1234)');
	expect(row).toHaveTextContent('Example Bank');
});

test('a row without a number shows no number', async () => {
	const screenWithout = structuredClone(updateAllScreen);
	screenWithout.sections[0].accounts[0].number_hint = null;
	setup({ update_all_screen: screenWithout });
	render(UpdateAll);
	const row = await screen.findByRole('group', { name: 'Chequing' });
	expect(row).not.toHaveTextContent('(');
});

test('Mark the rest unchanged skips a typed row, replaces the marked row and keeps the typed value', async () => {
	let loaded = 0;
	const fresh = structuredClone(updateAllScreen);
	fresh.sections[1].accounts[0].stale = false;
	fresh.sections[1].accounts[0].offer_unchanged = false;
	const staleHouse = {
		id: 'acc-house',
		name: '12 Main St.',
		number_hint: null,
		institution: null,
		last_on: '2026-09-30',
		has_balance: true
	};
	const calls = setup({
		check_update_row: changedRow,
		update_all_screen: () => (loaded++ === 0 ? updateAllScreen : fresh),
		snapshot_check: snapshotCheck({ stale: [staleHouse], unchanged_count: 1 }),
		mark_unchanged: {
			entry_ids: ['ent-9'],
			account_ids: ['acc-house'],
			check: snapshotCheck({ stale: [], unchanged_count: 0 })
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const field = within(chequing).getByLabelText('Cash CAD');
	await fireEvent.input(field, { target: { value: '1,250' } });
	await vi.waitFor(() => expect(field).toHaveClass('changed'));

	await fireEvent.click(screen.getByRole('button', { name: 'Record snapshot' }));
	const panel = await screen.findByRole('group', { name: 'Record snapshot' });
	await fireEvent.click(await within(panel).findByRole('button', { name: 'Mark 1 unchanged' }));
	await vi.waitFor(() => expect(panel).toHaveTextContent('Marked 1 account unchanged.'));

	expect(lastArgs(calls, 'mark_unchanged').skip).toEqual(['acc-chequing']);
	// Only the marked row was replaced; the typed value stays.
	await vi.waitFor(() => expect(loaded).toBeGreaterThan(1));
	await vi.waitFor(() =>
		expect(screen.getByRole('group', { name: '12 Main St.' })).not.toHaveTextContent(
			'Not updated since'
		)
	);
	expect(screen.getByRole('group', { name: 'Chequing' })).toBe(chequing);
	expect(within(chequing).getByLabelText('Cash CAD')).toHaveValue('1,250');
});

test('a holdings row shows its lines, with the last value and no part fields', async () => {
	setup({ update_all_screen: holdingsScreen });
	render(UpdateAll);
	const row = await screen.findByRole('group', { name: 'Example Brokerage' });
	expect(row).toHaveTextContent('EXA');
	expect(row).toHaveTextContent('USD cash');
	expect(within(row).queryByLabelText('Cash USD')).toBeNull();
	expect(within(row).getByLabelText(/Statement total USD/)).toBeInTheDocument();
});

test('a holdings row shows the core total and statement message, and a bad total does not block Save', async () => {
	const check = rowCheck({
		changed: true,
		total: {
			in_account_currency: amount('1,050.00', 'USD'),
			by_currency: [],
			text: 'Total 1,050.00 USD'
		},
		statement: {
			state: 'short',
			difference: amount('-100.00', 'USD'),
			message: 'Holdings are 100.00 USD short of the statement'
		}
	});
	setup({ update_all_screen: holdingsScreen, check_update_row: check });
	render(UpdateAll);
	const row = await screen.findByRole('group', { name: 'Example Brokerage' });
	await fireEvent.input(within(row).getByLabelText(/Statement total USD/), {
		target: { value: '1150' }
	});
	await vi.waitFor(() =>
		expect(screen.getByTestId('statement-acc-broker')).toHaveTextContent('100.00 USD short')
	);
	expect(screen.getByTestId('row-total-acc-broker')).toHaveTextContent('1,050.00 USD');
	await vi.waitFor(() => expect(within(row).getByRole('button', { name: 'Save' })).toBeEnabled());
});

const pasteAnswers = {
  holdings_paste_prompt: "P",
  read_pasted_holdings: {
    ...pasteReview,
    lines: [
      pasteLine({ position: 1 }),
      pasteLine({ position: 2, security_id: "sec-usd", label: "USD cash" }),
    ],
    removed: [],
  },
  apply_pasted_holdings: {
    holdings: [
      { security_id: "sec-exa", value: "5000", quantity: "" },
      { security_id: "sec-usd", value: "1200", quantity: "" },
    ],
    security_choices: securityChoices,
    statement_total: "6200",
  },
};

test("pasting into a holdings row fills its lines and statement total, and the row is checked", async () => {
  const calls = setup({ update_all_screen: holdingsScreen, ...pasteAnswers });
  render(UpdateAll);
  const row = await screen.findByRole("group", { name: "Example Brokerage" });
  await fireEvent.click(
    within(row).getByRole("button", { name: "Paste holdings" }),
  );
  await fireEvent.input(within(row).getByLabelText("Pasted holdings"), {
    target: { value: "{}" },
  });
  await fireEvent.click(within(row).getByRole("button", { name: "Read it" }));
  await fireEvent.click(
    await within(row).findByRole("button", { name: "Fill the holdings" }),
  );
  await vi.waitFor(() =>
    expect(within(row).getByLabelText("Value 1")).toHaveValue("5000"),
  );
  expect(within(row).getByLabelText("Value 2")).toHaveValue("1200");
  expect(within(row).getByLabelText(/Statement total USD/)).toHaveValue("6200");
  await vi.waitFor(() => {
    const asked = calls.filter((c) => c.cmd === "check_update_row").at(-1)!;
    const input = asked.args.row as RowInput;
    expect(input.holdings.map((h) => h.value)).toEqual(["5000", "1200"]);
    expect(input.statement_total).toBe("6200");
  });
  expect(calls.some((c) => c.cmd === "save_update_row")).toBe(false);
});

test("Paste holdings on a plain row switches it to holdings and opens the panel", async () => {
  setup(pasteAnswers);
  render(UpdateAll);
  const row = await screen.findByRole("group", { name: "Chequing" });
  await fireEvent.click(
    within(row).getByRole("button", { name: "Paste holdings" }),
  );
  expect(
    await within(row).findByLabelText("Pasted holdings"),
  ).toBeInTheDocument();
  expect(within(row).getByLabelText(/Statement total/)).toBeInTheDocument();
});

test('cancelling Paste holdings on a plain row puts the row back as it was', async () => {
	const calls = setup(pasteAnswers);
	render(UpdateAll);
	const row = await screen.findByRole('group', { name: 'Chequing' });
	const before = (within(row).getByLabelText('Cash CAD') as HTMLInputElement).value;
	await fireEvent.click(within(row).getByRole('button', { name: 'Paste holdings' }));
	await within(row).findByLabelText('Pasted holdings');
	await fireEvent.click(within(row).getByRole('button', { name: 'Cancel' }));
	expect(await within(row).findByLabelText('Cash CAD')).toHaveValue(before);
	expect(within(row).queryByLabelText('Pasted holdings')).toBeNull();
	expect(calls.some((c) => c.cmd === 'apply_pasted_holdings')).toBe(false);
});

test('a second paste with no statement total clears the total the first paste filled in', async () => {
	const second = { ...pasteAnswers.apply_pasted_holdings, statement_total: null };
	let n = 0;
	setup({
		update_all_screen: holdingsScreen,
		...pasteAnswers,
		apply_pasted_holdings: () => (n++ === 0 ? pasteAnswers.apply_pasted_holdings : second)
	});
	render(UpdateAll);
	const row = await screen.findByRole('group', { name: 'Example Brokerage' });
	for (let i = 0; i < 2; i++) {
		await fireEvent.click(within(row).getByRole('button', { name: 'Paste holdings' }));
		await fireEvent.input(within(row).getByLabelText('Pasted holdings'), { target: { value: '{}' } });
		await fireEvent.click(within(row).getByRole('button', { name: 'Read it' }));
		await fireEvent.click(await within(row).findByRole('button', { name: 'Fill the holdings' }));
		await vi.waitFor(() => expect(within(row).queryByLabelText('Pasted holdings')).toBeNull());
		if (i === 0) expect(within(row).getByLabelText(/Statement total USD/)).toHaveValue('6200');
	}
	expect(within(row).getByLabelText(/Statement total USD/)).toHaveValue('');
});
