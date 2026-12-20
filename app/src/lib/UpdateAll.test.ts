import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import UpdateAll from './UpdateAll.svelte';
import type { CheckinDraft, CheckinState } from './bindings.ts';
import {
	amount,
	checkinPreview,
	checkinScreen,
	choices,
	fakeCore,
	type Call
} from './testing.ts';

afterEach(() => clearMocks());

/** The last draft sent with `cmd`. */
function lastDraft(calls: Call[], cmd = 'update_checkin_draft'): CheckinDraft {
	return calls.filter((c) => c.cmd === cmd).at(-1)!.args.draft as CheckinDraft;
}

/** A fake core that echoes the draft, counting statuses the way the core does. */
function echo(args: Record<string, unknown>): CheckinState {
	const draft = args.draft as CheckinDraft;
	const confirmed = draft.rows.filter((r) => r.status === 'confirmed').length;
	const skipped = draft.rows.filter((r) => r.status === 'skipped').length;
	const left = draft.rows.length - confirmed - skipped;
	return {
		draft,
		preview: checkinPreview({
			rows: draft.rows.map((r) => ({
				status: r.status,
				parts: r.parts.map(() => ({ changed: false, difference: null }))
			})),
			confirmed,
			skipped,
			left,
			ready: left === 0 && confirmed > 0,
			to_do: left > 0 ? `${left} to confirm or skip` : null
		})
	};
}

function setup(answers: Record<string, unknown> = {}) {
	return fakeCore({
		checkin_screen: checkinScreen,
		form_choices: choices,
		update_checkin_draft: echo,
		...answers
	});
}

test('shows each account by type with its last balance, and the preview totals', async () => {
	const calls = setup();
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	expect(calls[0]).toEqual({ cmd: 'checkin_screen', args: { displayCurrency: 'CAD' } });

	expect(screen.getByRole('region', { name: 'Cash' })).toContainElement(chequing);
	expect(chequing).toHaveTextContent('Last: 1,000.00 CAD');
	expect(within(chequing).getByLabelText('Cash CAD')).toHaveValue('1000');
	expect(within(chequing).queryByText(/% yours/)).toBeNull();

	const house = screen.getByRole('group', { name: '12 Main St.' });
	expect(within(house).getByRole('button', { name: '50% yours' })).toBeInTheDocument();
	expect(within(house).getByLabelText('Book value CAD')).toHaveValue('400000');

	expect(screen.getByTestId('preview-net-worth')).toHaveTextContent('301,000.00 CAD');
	expect(screen.getByTestId('preview-change')).toHaveTextContent('+600.00 CAD');
	expect(screen.getByText('Change since 2026-09-30')).toBeInTheDocument();
	expect(screen.getByText('0 of 2 done')).toBeInTheDocument();
	expect(screen.getByText('2 to confirm or skip')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Save check-in' })).toBeDisabled();
});

test('typing sends the draft to the core and shows the difference it works out', async () => {
	const calls = setup({
		update_checkin_draft: (args: Record<string, unknown>) => {
			const state = echo(args);
			state.preview.rows[0].parts[0] = { changed: true, difference: amount('+250.00') };
			return state;
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const field = within(chequing).getByLabelText('Cash CAD');
	await fireEvent.input(field, { target: { value: '1,250' } });

	await vi.waitFor(() => expect(within(chequing).getByText('+250.00 CAD')).toBeInTheDocument());
	expect(field).toHaveClass('changed');
	expect(lastDraft(calls).rows[0].parts[0].amount).toBe('1,250');
});

test('Confirm and Skip lock rows, and Save sends the draft once every row is done', async () => {
	const calls = setup({
		save_checkin: { checkin_id: 'chk-1', date: '2026-12-20', entries: 1, skipped: 1 }
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	const house = screen.getByRole('group', { name: '12 Main St.' });

	await fireEvent.click(within(chequing).getByLabelText('Confirm'));
	await vi.waitFor(() => expect(chequing).toHaveTextContent('Confirmed'));
	expect(within(chequing).getByLabelText('Cash CAD')).toBeDisabled();
	expect(screen.getByRole('button', { name: 'Save check-in' })).toBeDisabled();

	await fireEvent.click(within(house).getByLabelText('Skip'));
	await vi.waitFor(() => expect(house).toHaveTextContent('Skipped'));
	expect(screen.getByText('2 of 2 done')).toBeInTheDocument();
	const save = screen.getByRole('button', { name: 'Save check-in' });
	await vi.waitFor(() => expect(save).toBeEnabled());

	await fireEvent.click(save);
	expect(await screen.findByText('Check-in saved for 2026-12-20')).toBeInTheDocument();
	expect(screen.getByRole('status')).toHaveTextContent('1 entry, 1 account skipped.');
	const sent = lastDraft(calls, 'save_checkin');
	expect(sent.rows.map((r) => r.status)).toEqual(['confirmed', 'skipped']);
});

test('a row the core puts back to open shows why, beside the field', async () => {
	setup({
		update_checkin_draft: (args: Record<string, unknown>) => {
			const state = echo(args);
			state.draft.rows[0].status = 'open';
			state.preview.rows[0].status = 'open';
			state.preview.errors = [
				{ field: 'rows.0.parts.0.amount', message: '"12k" is not a number' },
				{ field: 'rows.0', message: 'fix this row before confirming' }
			];
			return state;
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.input(within(chequing).getByLabelText('Cash CAD'), {
		target: { value: '12k' }
	});
	await fireEvent.click(within(chequing).getByLabelText('Confirm'));

	await vi.waitFor(() =>
		expect(within(chequing).getByText('fix this row before confirming')).toBeInTheDocument()
	);
	expect(within(chequing).getByText('"12k" is not a number')).toBeInTheDocument();
	expect(within(chequing).getByLabelText('Confirm')).not.toBeChecked();
	expect(within(chequing).getByLabelText('Cash CAD')).toHaveAttribute('aria-invalid', 'true');
	expect(within(chequing).getByLabelText('Cash CAD')).toBeEnabled();
});

test('fetches the rate when the core says so, and shows its tag', async () => {
	const calls = setup({
		checkin_screen: { ...checkinScreen, preview: checkinPreview({ rate_needs_fetch: true }) },
		fetch_checkin_rate: (args: Record<string, unknown>) => {
			const state = echo(args);
			state.draft = {
				...state.draft,
				fx_rate: '1.375',
				fx_source: 'bank_of_canada',
				fx_rate_date: '2026-12-18',
				fx_for: '2026-12-20'
			};
			state.preview.fx_tag = 'Bank of Canada, 2026-12-18';
			return state;
		}
	});
	render(UpdateAll);
	await vi.waitFor(() =>
		expect(screen.getByTestId('fx-tag')).toHaveTextContent('Bank of Canada, 2026-12-18')
	);
	expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('1.375');
	expect(calls.filter((c) => c.cmd === 'fetch_checkin_rate')).toHaveLength(1);

	// Typing over the rate marks it as typed.
	await fireEvent.input(screen.getByLabelText('1 USD in CAD'), { target: { value: '1.40' } });
	await vi.waitFor(() => expect(lastDraft(calls).fx_typed).toBe(true));
	expect(lastDraft(calls).fx_rate).toBe('1.40');
});

test('a failed fetch says to type the rate', async () => {
	setup({
		checkin_screen: { ...checkinScreen, preview: checkinPreview({ rate_needs_fetch: true }) },
		fetch_checkin_rate: () => {
			throw {
				field: 'fx_rate',
				message: "couldn't reach the Bank of Canada (offline): type the rate instead"
			};
		}
	});
	render(UpdateAll);
	expect(await screen.findByRole('alert')).toHaveTextContent('type the rate instead');
	expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('');
});

test('Start over asks first, then discards the draft and reloads', async () => {
	const calls = setup({ discard_checkin_draft: null });
	render(UpdateAll);
	await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.click(screen.getByRole('button', { name: 'Start over' }));
	expect(calls.some((c) => c.cmd === 'discard_checkin_draft')).toBe(false);
	expect(screen.getByText(/This clears everything typed/)).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(screen.queryByText(/This clears everything typed/)).toBeNull();

	await fireEvent.click(screen.getByRole('button', { name: 'Start over' }));
	const buttons = screen.getAllByRole('button', { name: 'Start over' });
	await fireEvent.click(buttons[0]);
	await vi.waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'checkin_screen')).toHaveLength(2)
	);
	expect(calls.some((c) => c.cmd === 'discard_checkin_draft')).toBe(true);
});

test('an added part has its own kind and currency, and can be removed', async () => {
	const calls = setup();
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.click(within(chequing).getByRole('button', { name: '+ Add part' }));
	await vi.waitFor(() => expect(lastDraft(calls).rows[0].parts).toHaveLength(2));
	expect(lastDraft(calls).rows[0].parts[1]).toEqual({
		kind: 'cash',
		currency: 'USD',
		amount: '0',
		added: true
	});
	expect(within(chequing).getByLabelText('Currency')).toHaveValue('USD');
	await fireEvent.click(within(chequing).getByRole('button', { name: 'Remove' }));
	await vi.waitFor(() => expect(lastDraft(calls).rows[0].parts).toHaveLength(1));
});

test('a save the core refuses shows its message and saves nothing', async () => {
	setup({
		update_checkin_draft: (args: Record<string, unknown>) => {
			const state = echo(args);
			state.preview.ready = true;
			state.preview.to_do = null;
			return state;
		},
		save_checkin: () => {
			throw { field: 'rows.0', message: 'the account closed on 2026-12-01' };
		}
	});
	render(UpdateAll);
	const chequing = await screen.findByRole('group', { name: 'Chequing' });
	await fireEvent.click(within(chequing).getByLabelText('Confirm'));
	const save = screen.getByRole('button', { name: 'Save check-in' });
	await vi.waitFor(() => expect(save).toBeEnabled());
	await fireEvent.click(save);
	await vi.waitFor(() =>
		expect(within(chequing).getByText('the account closed on 2026-12-01')).toBeInTheDocument()
	);
	expect(screen.queryByText(/Check-in saved/)).toBeNull();
});

test('a rate typed while the fetch is on its way is kept', async () => {
	let answer: (state: CheckinState) => void = () => {};
	const calls = setup({
		checkin_screen: { ...checkinScreen, preview: checkinPreview({ rate_needs_fetch: true }) },
		fetch_checkin_rate: (args: Record<string, unknown>) => {
			const state = echo(args);
			state.draft = {
				...state.draft,
				fx_rate: '1.375',
				fx_typed: false,
				fx_source: 'bank_of_canada',
				fx_rate_date: '2026-12-18',
				fx_for: '2026-12-20'
			};
			return new Promise<CheckinState>((resolve) => (answer = () => resolve(state)));
		}
	});
	render(UpdateAll);
	await vi.waitFor(() => expect(calls.some((c) => c.cmd === 'fetch_checkin_rate')).toBe(true));
	expect(screen.getByRole('button', { name: 'Save check-in' })).toBeDisabled();
	await fireEvent.input(screen.getByLabelText('1 USD in CAD'), { target: { value: '1.40' } });
	answer(echo({ draft: checkinScreen.draft }));
	await vi.waitFor(() => expect(screen.getByTestId('fx-tag')).not.toHaveTextContent('Fetching'));
	expect(screen.getByLabelText('1 USD in CAD')).toHaveValue('1.40');
	await vi.waitFor(() => expect(lastDraft(calls).fx_typed).toBe(true));
	expect(lastDraft(calls).fx_rate).toBe('1.40');
});
