import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import AccountsList from './AccountsList.svelte';
import { endUpdate } from './updateMode.svelte.ts';
import { resetAccountsView } from './accountsView.svelte.ts';
import { fakeCore, overview } from './testing.ts';

const nav = vi.hoisted(() => ({ goto: vi.fn() }));
vi.mock('$app/navigation', () => nav);

afterEach(() => {
	nav.goto.mockClear();
	clearMocks();
	endUpdate();
	resetAccountsView();
});

test('lists accounts by type then institution, with totals from the core', async () => {
	const calls = fakeCore({ accounts_overview: overview });
	render(AccountsList);

	expect(await screen.findByText('Chequing')).toBeInTheDocument();
	expect(calls.find((c) => c.cmd === 'accounts_overview')).toEqual({
		cmd: 'accounts_overview',
		args: {
			displayCurrency: 'CAD',
			grouping: 'type_institution',
			showClosed: false,
			typeName: null,
			lessLoans: false,
			sort: null
		}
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
	expect(asked).toContainEqual({ displayCurrency: 'CAD', grouping: 'group', showClosed: false, typeName: null, lessLoans: false, sort: null });
	expect(asked).toContainEqual({ displayCurrency: 'CAD', grouping: 'group', showClosed: true, typeName: null, lessLoans: false, sort: null });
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

// --- Update mode (spec 026) -------------------------------------------------

const undo = { entry_id: 'e1', previous: null };

const box = (name: string) => screen.getByRole('textbox', { name: `New balance for ${name}` });
const queryBox = (name: string) =>
	screen.queryByRole('textbox', { name: `New balance for ${name}` });

async function update() {
	await screen.findByText('Chequing');
	await fireEvent.click(screen.getByRole('button', { name: 'Update' }));
	await screen.findByRole('button', { name: 'Done' });
}

test('the buttons run from the regular steps to the occasional ones, all in one style', async () => {
	fakeCore({ accounts_overview: overview });
	render(AccountsList);
	const first = await screen.findByRole('button', { name: 'Update' });
	const bar = first.parentElement as HTMLElement;
	const buttons = [...bar.querySelectorAll('.btn')];
	expect(buttons.map((b) => b.textContent?.trim())).toEqual([
		'Update',
		'Manage groups',
		'Add account',
		'Export estate summary'
	]);
	expect(buttons.map((b) => b.className.replace(/svelte-\S+/, '').trim())).toEqual(
		Array(4).fill('btn')
	);
});

test('one Update button opens a box on every open account that one amount describes', async () => {
	const rows = structuredClone(overview);
	rows.sections[0].subsections[0].accounts[0].inline_editable = true;
	fakeCore({ accounts_overview: rows });
	render(AccountsList);
	await screen.findByText('Chequing');
	expect(screen.queryByRole('textbox')).toBeNull();
	expect(screen.getAllByRole('button', { name: /^Update\b/ })).toHaveLength(1);

	await update();
	expect(box('Chequing')).toHaveValue('1000');
	expect(box('Chequing')).toHaveFocus();
	expect(box('Second mortgage')).toHaveValue('');
	expect(
		screen.getByRole('button', { name: 'Accept and record the balance of Chequing' })
	).toBeInTheDocument();

	await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
	expect(screen.queryByRole('textbox')).toBeNull();
});

test('Enter saves the box and moves to the next; Escape and the red x close one box each', async () => {
	const calls = fakeCore({
		accounts_overview: overview,
		save_inline_balance: { saved: true, undo }
	});
	render(AccountsList);
	await update();
	const names = screen
		.getAllByRole('textbox')
		.map((b) => b.getAttribute('aria-label')!.replace('New balance for ', ''));
	expect(names.length).toBeGreaterThan(2);

	await fireEvent.input(box(names[0]), { target: { value: '1,250.50' } });
	await fireEvent.keyDown(box(names[0]), { key: 'Enter' });
	expect(box(names[1])).toHaveFocus();
	await waitFor(() => expect(queryBox(names[0])).toBeNull());
	expect(calls.find((c) => c.cmd === 'save_inline_balance')?.args).toMatchObject({
		amount: '1,250.50'
	});

	await fireEvent.keyDown(box(names[1]), { key: 'Escape' });
	expect(queryBox(names[1])).toBeNull();
	expect(box(names[2])).toHaveFocus();

	await fireEvent.click(
		screen.getByRole('button', { name: `Cancel the update of ${names[2]}` })
	);
	expect(queryBox(names[2])).toBeNull();
	expect(screen.getByRole('button', { name: 'Done' })).toBeInTheDocument();
	expect(calls.filter((c) => c.cmd === 'save_inline_balance')).toHaveLength(1);
});

test('a held Enter or Escape acts on one box only', async () => {
	const calls = fakeCore({
		accounts_overview: overview,
		save_inline_balance: { saved: true, undo }
	});
	render(AccountsList);
	await update();
	await fireEvent.keyDown(box('Chequing'), { key: 'Enter', repeat: true });
	await fireEvent.keyDown(box('Chequing'), { key: 'Escape', repeat: true });
	expect(box('Chequing')).toHaveFocus();
	expect(calls.some((c) => c.cmd === 'save_inline_balance')).toBe(false);
});

test('a save turns Updated green, and Undo puts it back with its box', async () => {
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
		}
	});
	render(AccountsList);
	await update();
	await fireEvent.click(
		screen.getByRole('button', { name: 'Accept and record the balance of Chequing' })
	);
	expect(await screen.findByText('2026-12-20 today')).toHaveClass('today');
	await waitFor(() => expect(queryBox('Chequing')).toBeNull());

	await fireEvent.click(screen.getByRole('button', { name: 'Undo the update of Chequing' }));
	await waitFor(() => expect(box('Chequing')).toHaveValue('1000'));
	expect(screen.queryByText('2026-12-20 today')).toBeNull();
	expect(calls.find((c) => c.cmd === 'undo_inline_balance')?.args).toEqual({ undo });
});

test('Done warns before dropping typed amounts, and saves nothing', async () => {
	const calls = fakeCore({ accounts_overview: overview });
	render(AccountsList);
	await update();
	await fireEvent.input(box('Chequing'), { target: { value: '5' } });

	await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
	expect(screen.getByRole('alert')).toHaveTextContent('Not saved yet: Chequing.');
	await fireEvent.click(screen.getByRole('button', { name: 'Keep updating' }));
	expect(box('Chequing')).toHaveValue('5');

	await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Drop and finish' }));
	expect(screen.queryByRole('textbox')).toBeNull();
	expect(calls.some((c) => c.cmd === 'save_inline_balance')).toBe(false);

	await update();
	expect(box('Chequing')).toHaveValue('1000');
});

test('update mode and typed text survive leaving the list and coming back', async () => {
	let rows = overview;
	fakeCore({ accounts_overview: () => rows });
	const first = render(AccountsList);
	await update();
	await fireEvent.input(box('Chequing'), { target: { value: '5' } });
	first.unmount();

	const second = render(AccountsList);
	await screen.findByRole('button', { name: 'Done' });
	await waitFor(() => expect(box('Chequing')).toHaveValue('5'));
	second.unmount();

	// Saved on the account's own page in the meantime: the box shows what is stored.
	rows = structuredClone(overview);
	rows.sections[0].subsections[0].accounts[0].edit_amount = '2000';
	render(AccountsList);
	await screen.findByRole('button', { name: 'Done' });
	await waitFor(() => expect(box('Chequing')).toHaveValue('2000'));
});

test('an account one box cannot describe shows only the pencil', async () => {
	const rows = structuredClone(overview);
	rows.sections[0].subsections[0].accounts[0].inline_editable = false;
	fakeCore({ accounts_overview: rows });
	render(AccountsList);
	await update();
	expect(queryBox('Chequing')).toBeNull();
	expect(
		screen.getByRole('button', { name: 'Open the entry form for Chequing' })
	).toBeInTheDocument();
	expect(
		screen.queryByRole('button', { name: 'Accept and record the balance of Chequing' })
	).toBeNull();
});

test('a refused save shows the core message under the box and keeps it open', async () => {
	fakeCore({
		accounts_overview: overview,
		save_inline_balance: () => {
			throw { message: '"abc" is not a number', field: 'amount' };
		}
	});
	render(AccountsList);
	await update();
	await fireEvent.input(box('Chequing'), { target: { value: 'abc' } });
	await fireEvent.click(
		screen.getByRole('button', { name: 'Accept and record the balance of Chequing' })
	);
	expect(await screen.findByRole('alert')).toHaveTextContent('"abc" is not a number');
	expect(box('Chequing')).toHaveValue('abc');
});

test('closed accounts are one flat list at the bottom of the table', async () => {
	const data = structuredClone(overview);
	const chequing = data.sections[0].subsections[0].accounts[0];
	data.sections = data.sections.slice(1);
	data.closed = [{ ...chequing, closed_on: '2026-12-01', balance: null, share: null }];
	fakeCore({ accounts_overview: data });
	render(AccountsList);
	const link = await screen.findByRole('link', { name: 'Chequing' });
	const rows = screen.getAllByRole('row');
	expect(rows.at(-2)).toHaveTextContent('Closed accounts');
	expect(rows.at(-1)).toContainElement(link);
	expect(rows.at(-1)).toHaveTextContent('closed 2026-12-01');
	expect(link).toHaveAttribute('href', '/accounts/acc-chequing');
});

test('a list with only closed accounts is not empty', async () => {
	const data = structuredClone(overview);
	data.closed = [{ ...data.sections[0].subsections[0].accounts[0], closed_on: '2026-12-01' }];
	data.sections = [];
	data.open_count = 0;
	fakeCore({ accounts_overview: data });
	render(AccountsList);
	expect(await screen.findByRole('link', { name: 'Chequing' })).toBeInTheDocument();
	expect(screen.queryByText('No accounts yet.')).toBeNull();
});

test('a closed account gets no box; the Updated cell is plain unless today', async () => {
	const closed = structuredClone(overview);
	closed.closed = closed.sections[0].subsections[0].accounts.splice(0, 1);
	closed.closed[0].closed_on = '2026-12-01';
	fakeCore({ accounts_overview: closed });
	render(AccountsList);
	await update();
	expect(queryBox('Chequing')).toBeNull();
	expect(box('Mortgage')).toBeInTheDocument();
	expect(screen.getAllByText('2026-12-01', { selector: 'td' })[0]).not.toHaveClass('today');
});

test('the Updated cell shows today, the last week and older apart', async () => {
	const shaded = structuredClone(overview);
	const [today, week, older] = shaded.sections
		.flatMap((s) => s.subsections)
		.flatMap((s) => s.accounts);
	Object.assign(today, { updated_on: '2026-12-20', updated_today: true, updated_this_week: true });
	Object.assign(week, { updated_on: '2026-12-15', updated_this_week: true });
	Object.assign(older, { updated_on: '2026-12-01' });
	fakeCore({ accounts_overview: shaded });
	render(AccountsList);
	expect(await screen.findByText('2026-12-20 today')).toHaveClass('today');
	expect(screen.getByText('2026-12-15', { selector: 'td' })).toHaveClass('week');
	const plain = screen.getByText('2026-12-01', { selector: 'td' });
	expect(plain).toHaveClass('muted');
	expect(plain).not.toHaveClass('week');
});

test('an account with no entry takes a first entry from its box, and a debt box says owed', async () => {
	const calls = fakeCore({
		accounts_overview: overview,
		save_inline_balance: { saved: true, undo }
	});
	render(AccountsList);
	await update();
	expect(screen.queryByText('No entries yet')).toBeNull();
	expect(box('Second mortgage').closest('td')).toHaveTextContent(/[A-Z]{3} owed/);
	await fireEvent.input(box('Second mortgage'), { target: { value: '0' } });
	await fireEvent.click(
		screen.getByRole('button', { name: 'Accept and record the balance of Second mortgage' })
	);
	await waitFor(() =>
		expect(calls.find((c) => c.cmd === 'save_inline_balance')?.args).toEqual({
			accountId: 'acc-new',
			amount: '0',
			displayCurrency: 'CAD'
		})
	);
});

test('asks for shares in the currency picked on the dashboard', async () => {
	const calls = fakeCore({ accounts_overview: overview, dashboard_currency: 'USD' });
	render(AccountsList);

	await screen.findByText('Chequing');
	expect(calls.find((c) => c.cmd === 'accounts_overview')!.args).toMatchObject({
		displayCurrency: 'USD'
	});
});

test('a type filter asks the core for that type and can be changed or cleared', async () => {
	const calls = fakeCore({
		accounts_overview: {
			...overview,
			filtered: { type_name: 'Cash', open_count: 1, total: overview.sections[0].total }
		}
	});
	render(AccountsList, { type: 'Cash' });
	await screen.findByText('Chequing');
	expect(calls.find((c) => c.cmd === 'accounts_overview')!.args).toMatchObject({
		typeName: 'Cash'
	});

	const clear = screen.getByRole('button', { name: 'Show all types, not only Cash' });
	expect(clear.parentElement).toHaveTextContent('1 account, 1,000.00 CAD');
	await fireEvent.click(clear);
	expect(nav.goto).toHaveBeenLastCalledWith('/accounts', expect.anything());

	await fireEvent.change(screen.getByRole('combobox', { name: 'Type' }), {
		target: { value: 'Mortgage' }
	});
	expect(nav.goto).toHaveBeenLastCalledWith('/accounts?type=Mortgage', expect.anything());
});

test('Done warns about a typed amount the type filter has hidden', async () => {
	fakeCore({
		accounts_overview: ({ typeName }: { typeName: string | null }) =>
			typeName ? { ...overview, sections: [] } : overview
	});
	const { rerender } = render(AccountsList);
	await screen.findByText('Chequing');
	await fireEvent.click(screen.getByRole('button', { name: 'Update' }));
	const box = screen.getAllByRole('textbox')[0];
	await fireEvent.input(box, { target: { value: '1234' } });

	await rerender({ type: 'Mortgage' });
	await waitFor(() => expect(screen.queryByText('Chequing')).not.toBeInTheDocument());
	await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
	expect(screen.getByRole('alert')).toHaveTextContent('Not saved yet: Chequing');
});

test('a row that shows part of an account says which part, and of how much', async () => {
	const narrowed = structuredClone(overview);
	const [first] = narrowed.sections[0].subsections[0].accounts;
	first.partial = { cash_only: true, whole: { amount: '5000', currency: 'CAD', text: '5,000.00' } };
	fakeCore({ accounts_overview: () => narrowed });
	render(AccountsList, { type: 'Cash' });

	expect(await screen.findByText('Cash only')).toBeTruthy();
	expect(screen.getByText('of 5,000.00')).toBeTruthy();
});

test('Export estate summary asks where to save and shows the path', async () => {
	const calls = fakeCore({
		accounts_overview: overview,
		dashboard_currency: 'CAD',
		'plugin:dialog|save': '/usb/summary.pdf',
		export_estate_summary: '/usb/summary.pdf'
	});
	render(AccountsList);
	await fireEvent.click(await screen.findByRole('button', { name: 'Export estate summary' }));
	expect(await screen.findByText('Saved to /usb/summary.pdf')).toBeInTheDocument();
	const exported = calls.find((c) => c.cmd === 'export_estate_summary')!;
	expect(exported.args).toEqual({ path: '/usb/summary.pdf', displayCurrency: 'CAD' });
});

test('a column heading makes one flat sorted list, and Group by brings the groups back', async () => {
	const rows = overview.sections.flatMap((s) => s.subsections).flatMap((s) => s.accounts);
	const calls = fakeCore({
		accounts_overview: ({ sort }: { sort: unknown }) =>
			sort ? { ...overview, sections: [], sorted: rows } : overview
	});
	const first = render(AccountsList);
	await screen.findByText('Chequing');
	const sorts = () => calls.filter((c) => c.cmd === 'accounts_overview').map((c) => c.args);

	await fireEvent.click(screen.getByRole('button', { name: 'Balance' }));
	const heading = () => screen.getByRole('columnheader', { name: 'Balance' });
	await waitFor(() => expect(screen.getByRole('columnheader', { name: 'Type' })).toBeInTheDocument());
	expect(sorts().at(-1)).toMatchObject({ sort: { column: 'balance', descending: true } });
	expect(heading()).toHaveAttribute('aria-sort', 'descending');
	expect(screen.getByRole('columnheader', { name: 'Institution' })).toBeInTheDocument();
	expect(screen.getByRole('columnheader', { name: 'Tax treatment' })).toBeInTheDocument();
	expect(document.querySelectorAll('tr.grp')).toHaveLength(0);
	for (const b of within(screen.getByRole('group', { name: 'Group by' })).getAllByRole('button')) {
		expect(b).toHaveAttribute('aria-pressed', 'false');
	}

	await fireEvent.click(screen.getByRole('button', { name: 'Balance' }));
	await waitFor(() => expect(heading()).toHaveAttribute('aria-sort', 'ascending'));
	await fireEvent.click(screen.getByRole('button', { name: 'Account' }));
	await waitFor(() =>
		expect(sorts().at(-1)).toMatchObject({ sort: { column: 'account', descending: false } })
	);

	// It is still sorted after a visit to an account.
	first.unmount();
	render(AccountsList);
	await screen.findByText('Chequing');
	expect(screen.getByRole('columnheader', { name: 'Account' })).toHaveAttribute(
		'aria-sort',
		'ascending'
	);

	await fireEvent.click(screen.getByRole('button', { name: 'Type, then institution' }));
	await waitFor(() => expect(document.querySelectorAll('tr.grp').length).toBeGreaterThan(0));
	expect(sorts().at(-1)).toMatchObject({ sort: null });
	expect(screen.getByRole('button', { name: 'Type, then institution' })).toHaveAttribute(
		'aria-pressed',
		'true'
	);
});
