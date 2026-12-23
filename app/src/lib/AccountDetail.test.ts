import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import AccountDetail from './AccountDetail.svelte';
import { choices, detail, fakeCore, newEntry, propertyChart } from './testing.ts';

afterEach(() => clearMocks());

test("shows the account's details and its entries, newest first", async () => {
	const calls = fakeCore({ account_detail: detail });
	render(AccountDetail, { id: 'acc-broker' });

	expect(await screen.findByRole('heading', { name: 'Example Brokerage' })).toBeInTheDocument();
	expect(calls.find((c) => c.cmd === 'account_detail')).toEqual({
		cmd: 'account_detail',
		args: { id: 'acc-broker', displayCurrency: 'CAD' }
	});
	expect(screen.getByText('Tax treatment').parentElement).toHaveTextContent('TFSA');
	expect(screen.getByText('Account number').parentElement).toHaveTextContent('(9876)');

	const rows = screen.getAllByRole('row').slice(1);
	expect(rows[0]).toHaveTextContent('2026-12-01');
	expect(rows[0]).toHaveTextContent('Cash 100.00 USD');
	expect(rows[0]).toHaveTextContent('Invested 900.00 USD');
	expect(rows[0]).toHaveTextContent('1,000.00 USD');
	expect(rows[0]).toHaveTextContent('1,400.00 CAD');
	expect(rows[0]).toHaveTextContent('Made-up entry');
	expect(rows[1]).toHaveTextContent('2026-09-30');
});

test('shows the institution and last 4 digits under the title, leaving out what is empty', async () => {
	fakeCore({ account_detail: detail });
	const { unmount } = render(AccountDetail, { id: 'acc-broker' });
	expect(await screen.findByTestId('subtitle')).toHaveTextContent('Example Broker · (9876)');
	unmount();

	fakeCore({ account_detail: { ...detail, institution: null } });
	const second = render(AccountDetail, { id: 'acc-broker' });
	expect(await screen.findByTestId('subtitle')).toHaveTextContent(/^\(9876\)$/);
	second.unmount();

	fakeCore({
		account_detail: { ...detail, institution: null, number_hint: null }
	});
	render(AccountDetail, { id: 'acc-broker' });
	await screen.findByRole('heading', { name: 'Example Brokerage' });
	expect(screen.queryByTestId('subtitle')).toBeNull();
});

test('shows book value and appreciation for property', async () => {
	const house = {
		...detail,
		entries: [
			{
				...detail.entries[1],
				book_value: { amount: '400000', currency: 'CAD', text: '400,000.00' },
				appreciation: { amount: '100000', currency: 'CAD', text: '100,000.00' }
			}
		]
	};
	fakeCore({ account_detail: house });
	render(AccountDetail, { id: 'acc-house' });
	expect(await screen.findByText(/Cost basis 400,000.00 CAD/)).toHaveTextContent(
		'appreciation 100,000.00 CAD'
	);
});

test('deleting an entry asks first, then calls the core', async () => {
	const calls = fakeCore({ account_detail: detail, delete_entry: null });
	render(AccountDetail, { id: 'acc-broker' });
	await screen.findByText('Made-up entry');

	const row = screen.getByText('Made-up entry').closest('tr')!;
	await fireEvent.click(within(row).getByRole('button', { name: 'Delete' }));
	expect(within(row).getByText('Delete this entry?')).toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'delete_entry')).toBe(false);

	await fireEvent.click(within(row).getByRole('button', { name: 'Cancel' }));
	expect(screen.queryByText('Delete this entry?')).toBeNull();

	await fireEvent.click(within(row).getByRole('button', { name: 'Delete' }));
	await fireEvent.click(within(row).getByRole('button', { name: 'Delete' }));
	await screen.findAllByText('Made-up entry');
	expect(calls).toContainEqual({ cmd: 'delete_entry', args: { id: 'ent-2' } });
});

test("closing shows the core's message beside the date", async () => {
	const calls = fakeCore({
		account_detail: detail,
		close_account: () => {
			throw {
				field: 'closed_on',
				message: 'the account has entries on or after this date'
			};
		}
	});
	render(AccountDetail, { id: 'acc-broker' });
	await fireEvent.click(await screen.findByRole('button', { name: 'Close account' }));
	expect(screen.getByLabelText('Closing date')).toHaveValue('2026-12-20');
	await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('entries on or after this date');
	expect(screen.getByLabelText('Closing date')).toHaveAttribute('aria-invalid', 'true');
	expect(calls).toContainEqual({
		cmd: 'close_account',
		args: { id: 'acc-broker', date: '2026-12-20' }
	});
});

test('a closed account offers Reopen instead of Close and Add entry', async () => {
	const calls = fakeCore({
		account_detail: { ...detail, closed_on: '2026-12-15' },
		reopen_account: null
	});
	render(AccountDetail, { id: 'acc-broker' });
	await fireEvent.click(await screen.findByRole('button', { name: 'Reopen' }));
	expect(screen.queryByRole('button', { name: 'Add entry' })).toBeNull();
	expect(calls).toContainEqual({
		cmd: 'reopen_account',
		args: { id: 'acc-broker' }
	});
});

test('Add entry opens the entry form for a single entry', async () => {
	const calls = fakeCore({
		account_detail: detail,
		entry_form: newEntry,
		form_choices: choices
	});
	render(AccountDetail, { id: 'acc-broker' });
	await fireEvent.click(await screen.findByRole('button', { name: 'Add entry' }));
	expect(await screen.findByRole('form', { name: 'New entry' })).toBeInTheDocument();
	expect(calls).toContainEqual({
		cmd: 'entry_form',
		args: { accountId: 'acc-broker', entryId: null }
	});
});

test("a failed action keeps the core's message on screen after reloading", async () => {
	fakeCore({
		account_detail: { ...detail, closed_on: '2026-12-15' },
		reopen_account: () => {
			throw { field: null, message: 'the account is in use' };
		}
	});
	render(AccountDetail, { id: 'acc-broker' });
	await fireEvent.click(await screen.findByRole('button', { name: 'Reopen' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('the account is in use');
	await new Promise((r) => setTimeout(r, 20));
	expect(screen.getByRole('alert')).toHaveTextContent('the account is in use');
});

test('draws the value chart, with book value dashed, for an account that has entries', async () => {
	fakeCore({ account_detail: detail, account_chart: propertyChart });
	render(AccountDetail, { id: 'acc-broker' });
	expect(await screen.findByRole('img', { name: 'Value over time, in CAD' })).toBeInTheDocument();
	expect(screen.getByText('Value (whole account, before ownership)')).toBeInTheDocument();
	expect(screen.getByText('Cost basis')).toBeInTheDocument();
});

test('calls a liability chart "Amount owed" and draws nothing without entries', async () => {
	fakeCore({
		account_detail: detail,
		account_chart: { ...propertyChart, owed: true }
	});
	const view = render(AccountDetail, { id: 'acc-broker' });
	expect(
		await screen.findByRole('img', { name: 'Amount owed over time, in CAD' })
	).toBeInTheDocument();
	view.unmount();

	fakeCore({ account_detail: detail });
	render(AccountDetail, { id: 'acc-broker' });
	await screen.findByRole('heading', { name: 'Example Brokerage' });
	expect(screen.queryByRole('img')).not.toBeInTheDocument();
});

test("lists each entry's holdings, open on the newest only, and the asset class line", async () => {
	const h = (name: string, symbol: string, value: string, quantity: string | null) => ({
		security_id: `sec-${name}`,
		symbol,
		name,
		class_label: 'Equities / US equity',
		kind_label: 'Investment',
		value: { amount: value.replace(',', ''), currency: 'USD', text: value },
		quantity
	});
	const withHoldings = {
		...detail,
		entries: [
			{
				...detail.entries[0],
				holdings: [h('Example US Equity ETF', 'EXA', '1,000.00', '12.5')]
			},
			{
				...detail.entries[1],
				holdings: [h('Example US Equity ETF', 'EXA', '800.00', null)]
			}
		]
	};
	fakeCore({ account_detail: withHoldings });
	render(AccountDetail, { id: 'acc-broker' });
	await screen.findByRole('heading', { name: 'Example Brokerage' });
	expect(screen.getByText('Asset class:').parentElement).toHaveTextContent(/^Asset class: Equities$/);
	const open = document.querySelectorAll('details');
	expect(open).toHaveLength(2);
	expect((open[0] as HTMLDetailsElement).open).toBe(true);
	expect((open[1] as HTMLDetailsElement).open).toBe(false);
	expect(open[0]).toHaveTextContent('Holdings (1)');
	expect(open[0]).toHaveTextContent('EXA · Example US Equity ETF');
	expect(open[0]).toHaveTextContent('Equities / US equity');
	expect(open[0]).toHaveTextContent('1,000.00 USD');
	expect(open[0]).toHaveTextContent('12.5');
});

test('Add entry after an Update opens the empty form, not the Update one', async () => {
	const calls = fakeCore({
		account_detail: detail,
		form_choices: choices,
		entry_form: newEntry,
		entry_form_from_update: newEntry
	});
	render(AccountDetail, { id: 'acc-broker', openNew: true, fromUpdate: true, amount: '5' });
	await screen.findByRole('form', { name: 'New entry' });
	expect(calls.some((c) => c.cmd === 'entry_form_from_update')).toBe(true);
	expect(calls.some((c) => c.cmd === 'entry_form')).toBe(false);

	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Add entry' }));
	await screen.findByRole('form', { name: 'New entry' });
	expect(calls.filter((c) => c.cmd === 'entry_form_from_update')).toHaveLength(1);
	expect(calls.some((c) => c.cmd === 'entry_form')).toBe(true);
});

test('says when no asset class is selected, with the rest behind Details', async () => {
	fakeCore({ account_detail: { ...detail, asset_class: null } });
	render(AccountDetail, { id: 'acc-broker' });
	expect(await screen.findByText('No asset class selected for account')).toBeInTheDocument();
	expect(screen.getByRole('link', { name: 'Choose an asset class' })).toHaveAttribute(
		'href',
		'/accounts/acc-broker/edit'
	);
});
