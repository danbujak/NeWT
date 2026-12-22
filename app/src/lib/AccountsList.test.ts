import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import AccountsList from './AccountsList.svelte';
import { fakeCore, overview } from './testing.ts';

afterEach(() => clearMocks());

test('lists accounts by type then institution, with totals from the core', async () => {
	const calls = fakeCore({ accounts_overview: overview });
	render(AccountsList);

	expect(await screen.findByText('Chequing')).toBeInTheDocument();
	expect(calls[0]).toEqual({
		cmd: 'accounts_overview',
		args: { displayCurrency: 'CAD', grouping: 'type_institution', showClosed: false }
	});
	expect(screen.getByText(/3 open accounts/)).toHaveTextContent('Net worth 201,400.00 CAD');

	const rows = screen.getAllByRole('row');
	const texts = rows.map((r) =>
		Array.from((r as HTMLTableRowElement).cells)
			.map((c) => c.textContent?.trim())
			.filter(Boolean)
			.join(' ')
	);
	expect(texts).toContain('Cash 1,000.00 CAD');
	expect(texts.filter((t) => t === 'Example Bank')).toEqual([]);
	expect(texts).toContain('Mortgage -300,000.00 CAD');

	const chequing = screen.getByRole('link', { name: 'Chequing' }).closest('tr')!;
	expect(chequing).toHaveTextContent('(1234)');
	expect(chequing).toHaveTextContent('2026-12-01');
	expect(screen.getByRole('link', { name: 'Chequing' })).toHaveAttribute(
		'href',
		'/accounts/acc-chequing'
	);

	const mortgage = screen.getByRole('link', { name: 'Mortgage' }).closest('tr')!;
	expect(within(mortgage).getByText('50%')).toBeInTheDocument();
	expect(within(mortgage).getByText('-600,000.00 CAD')).toBeInTheDocument();

	// Grouped by type then institution, the institution is a column, not a separator row.
	expect(screen.getByRole('columnheader', { name: 'Institution' })).toBeInTheDocument();
	expect(within(chequing).getByText('Example Bank')).toBeInTheDocument();
	expect(chequing).not.toHaveTextContent('· Example Bank');

	const empty = screen.getByRole('link', { name: 'Second mortgage' }).closest('tr')!;
	expect(empty).toHaveTextContent('No entries yet');
});

test('the group-by switch and show closed ask the core again', async () => {
	const calls = fakeCore({ accounts_overview: overview });
	render(AccountsList);
	await screen.findByText('Chequing');

	await fireEvent.click(screen.getByRole('button', { name: 'Account group' }));
	expect(screen.getByRole('button', { name: 'Account group' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	await fireEvent.click(screen.getByRole('checkbox', { name: 'Show closed' }));
	await screen.findByRole('columnheader', { name: 'Type' });

	const asked = calls.filter((c) => c.cmd === 'accounts_overview').map((c) => c.args);
	expect(asked).toContainEqual({ displayCurrency: 'CAD', grouping: 'group', showClosed: false });
	expect(asked).toContainEqual({ displayCurrency: 'CAD', grouping: 'group', showClosed: true });
});

test('a missing FX rate is explained, not guessed', async () => {
	fakeCore({
		accounts_overview: { ...overview, net_worth: null, missing_rates: ['USD to CAD'] }
	});
	render(AccountsList);
	expect(await screen.findByRole('status')).toHaveTextContent('USD to CAD');
	expect(screen.getByText(/open accounts/)).toHaveTextContent('Net worth unavailable');
});

test('the missing-rate note has a box to save a rate, which reloads the list', async () => {
	let missing = true;
	const calls = fakeCore({
		accounts_overview: () => ({
			...overview,
			net_worth: missing ? null : overview.net_worth,
			missing_rates: missing ? ['USD to CAD'] : []
		}),
		save_manual_rate: () => {
			missing = false;
			return null;
		}
	});
	render(AccountsList);
	await screen.findByRole('status');
	const save = screen.getByRole('button', { name: 'Save rate' });
	expect(save).toBeDisabled();
	await fireEvent.input(screen.getByLabelText('1 USD in CAD'), { target: { value: '1.38' } });
	await fireEvent.click(save);
	await waitFor(() => expect(screen.queryByRole('status')).toBeNull());
	expect(calls.find((c) => c.cmd === 'save_manual_rate')!.args).toEqual({
		date: overview.as_of,
		rate: '1.38'
	});
});

test('Fetch rate asks the core, shows the rate tag and reloads; a failure shows its message', async () => {
	let missing = true;
	let fail = true;
	const calls = fakeCore({
		accounts_overview: () => ({
			...overview,
			net_worth: missing ? null : overview.net_worth,
			missing_rates: missing ? ['USD to CAD'] : []
		}),
		fetch_update_rate: () => {
			if (fail) throw { field: 'rate', message: 'the Bank of Canada is unreachable' };
			missing = false;
			return { rate: {}, tag: 'Bank of Canada, 2026-12-18', needs_fetch: false, error: null };
		}
	});
	render(AccountsList);
	await screen.findByRole('status');
	await fireEvent.click(screen.getByRole('button', { name: 'Fetch rate' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('unreachable');
	fail = false;
	await fireEvent.click(screen.getByRole('button', { name: 'Fetch rate' }));
	expect(await screen.findByText('Rate: Bank of Canada, 2026-12-18')).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Fetch rate' })).toBeNull();
	expect(calls.filter((c) => c.cmd === 'fetch_update_rate')).toHaveLength(2);
});

test('there is no Update all button or link on the list', async () => {
	fakeCore({ accounts_overview: overview });
	render(AccountsList);
	await screen.findByText(/open accounts/);
	expect(screen.queryByRole('link', { name: 'Update all' })).toBeNull();
});

test('an empty database says how to start', async () => {
	fakeCore({ accounts_overview: { ...overview, open_count: 0, net_worth: amountZero(), sections: [] } });
	render(AccountsList);
	expect(await screen.findByText(/No accounts yet/)).toBeInTheDocument();
});

test('shows the error when the database could not be opened', async () => {
	fakeCore({
		accounts_overview: () => {
			throw { field: null, message: "can't open newt.db: update NeWT" };
		}
	});
	render(AccountsList);
	expect(await screen.findByRole('alert')).toHaveTextContent("can't open newt.db: update NeWT");
});

function amountZero() {
	return { amount: '0', currency: 'CAD', text: '0.00' };
}

test('grouped by account group, each row shows its institution', async () => {
	fakeCore({ accounts_overview: overview });
	render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(screen.getByRole('button', { name: 'Account group' }));
	await screen.findByRole('columnheader', { name: 'Type' });
	const chequing = screen.getByRole('link', { name: 'Chequing' }).closest('tr')!;
	expect(chequing).toHaveTextContent('(1234) · Example Bank');
});

test('grouped by institution then type, the type is a column, not a separator row', async () => {
	fakeCore({ accounts_overview: overview });
	render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(screen.getByRole('button', { name: 'Institution, then type' }));
	expect(screen.getByRole('button', { name: 'Institution, then type' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
	expect(screen.getByRole('columnheader', { name: 'Type' })).toBeInTheDocument();
	expect(screen.queryByRole('columnheader', { name: 'Institution' })).toBeNull();
});

// --- Update button (spec 026) ---------------------------------------------

const undo = { entry_id: 'e1', previous: null };

test('Update turns the balance into a focused box with three buttons; Escape and the red x cancel', async () => {
	fakeCore({ accounts_overview: overview });
	render(AccountsList);
	await screen.findByText('Chequing');

	await fireEvent.click(
		screen.getByRole('button', { name: 'Update Chequing' }),
	);
	const box = screen.getByRole('textbox', { name: 'New balance for Chequing' });
	expect(box).toHaveValue('1000');
	expect(box).toHaveFocus();
	expect(
		screen.getByRole('button', { name: /^Accept and record/ }),
	).toBeInTheDocument();
	expect(
		screen.getByRole('button', { name: /^Open the entry form/ }),
	).toBeInTheDocument();

	await fireEvent.keyDown(box, { key: 'Escape' });
	expect(screen.queryByRole('textbox')).toBeNull();

	await fireEvent.click(
		screen.getByRole('button', { name: 'Update Chequing' }),
	);
	await fireEvent.input(screen.getByRole('textbox'), {
		target: { value: '5' },
	});
	await fireEvent.click(
		screen.getByRole('button', { name: /^Cancel the update/ }),
	);
	expect(screen.queryByRole('textbox')).toBeNull();
});

test('the green check and Enter send the typed text to the core and reload the list', async () => {
	let rows = overview;
	const calls = fakeCore({
		accounts_overview: () => rows,
		save_inline_balance: () => {
			rows = structuredClone(overview);
			rows.sections[0].subsections[0].accounts[0].updated_today = true;
			rows.sections[0].subsections[0].accounts[0].updated_on = '2026-12-20';
			return { saved: true, undo };
		},
		undo_inline_balance: () => {
			rows = overview;
			return null;
		},
	});
	render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(
		screen.getByRole('button', { name: 'Update Chequing' }),
	);
	const box = screen.getByRole('textbox');
	await fireEvent.input(box, { target: { value: '1,250.50' } });
	await fireEvent.keyDown(box, { key: 'Enter' });

	expect(
		await screen.findByText('Saved ·', { exact: false }),
	).toBeInTheDocument();
	expect(calls.find((c) => c.cmd === 'save_inline_balance')?.args).toEqual({
		accountId: 'acc-chequing',
		amount: '1,250.50',
		displayCurrency: 'CAD',
	});
	expect(screen.queryByRole('textbox')).toBeNull();
	const cell = screen.getByText('2026-12-20 today');
	expect(cell).toHaveClass('today');

	const undoButton = screen.getByRole('button', { name: 'Undo the update of Chequing' });
	await waitFor(() => expect(undoButton).toBeEnabled());
	await fireEvent.click(undoButton);
	await waitFor(() => expect(screen.queryByText('2026-12-20 today')).toBeNull());
	expect(calls.find((c) => c.cmd === 'undo_inline_balance')?.args).toEqual({ undo });
	expect(screen.queryByText('Saved ·', { exact: false })).toBeNull();
});

test('a refused save shows the core message under the box and keeps it open', async () => {
	fakeCore({
		accounts_overview: overview,
		save_inline_balance: () => {
			throw { message: '"abc" is not a number', field: 'amount' };
		},
	});
	render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(
		screen.getByRole('button', { name: 'Update Chequing' }),
	);
	await fireEvent.input(screen.getByRole('textbox'), {
		target: { value: 'abc' },
	});
	await fireEvent.click(
		screen.getByRole('button', { name: /^Accept and record/ }),
	);
	expect(await screen.findByRole('alert')).toHaveTextContent(
		'"abc" is not a number',
	);
	expect(screen.getByRole('textbox')).toBeInTheDocument();
});

test('only open accounts get an Update button; the Updated cell is plain unless today', async () => {
	const closed = structuredClone(overview);
	const row = closed.sections[0].subsections[0].accounts[0];
	row.closed_on = '2026-12-01';
	fakeCore({ accounts_overview: closed });
	render(AccountsList);
	await screen.findByText('Chequing');
	expect(screen.queryByRole('button', { name: 'Update Chequing' })).toBeNull();
	expect(
		screen.getByRole('button', { name: 'Update Mortgage' }),
	).toBeInTheDocument();
	expect(screen.getAllByText('2026-12-01', { selector: 'td' })[0]).not.toHaveClass(
		'today',
	);
});

test('Record snapshot on the list skips rows with an edited box', async () => {
	const calls = fakeCore({
		accounts_overview: overview,
		snapshot_check: {
			date: '2026-12-20',
			today: '2026-12-20',
			stale: [],
			updated: 0,
			total: 3,
			net_worth: null,
			missing_rates: [],
			last_snapshot: null,
			change: null,
			snapshot_on_date: false,
			message: '',
			unchanged_count: 0,
		},
	});
	render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(
		screen.getByRole('button', { name: 'Update Chequing' }),
	);
	await fireEvent.input(screen.getByRole('textbox'), {
		target: { value: '1111' },
	});
	await fireEvent.click(
		screen.getByRole('button', { name: /Record snapshot/ }),
	);
	await screen.findByRole('group', { name: 'Record snapshot' });
	const check = calls.filter((c) => c.cmd === 'snapshot_check').at(-1);
	expect(check?.args.skipAccountIds ?? check?.args.skip).toEqual([
		'acc-chequing',
	]);
});

test('an account with no entry gets a box for its first entry, and a debt box says owed', async () => {
	const calls = fakeCore({
		accounts_overview: overview,
		save_inline_balance: { saved: true, undo }
	});
	render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(screen.getByRole('button', { name: 'Update Second mortgage' }));
	const box = screen.getByRole('textbox', { name: 'New balance for Second mortgage' });
	expect(box).toHaveValue('');
	expect(screen.queryByText('No entries yet')).toBeNull();
	expect(screen.getByText('owed')).toBeInTheDocument();
	await fireEvent.input(box, { target: { value: '0' } });
	await fireEvent.click(screen.getByRole('button', { name: /^Accept and record/ }));
	await waitFor(() =>
		expect(calls.find((c) => c.cmd === 'save_inline_balance')?.args).toEqual({
			accountId: 'acc-new',
			amount: '0',
			displayCurrency: 'CAD'
		})
	);
});
