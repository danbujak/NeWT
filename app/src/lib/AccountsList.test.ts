import { fireEvent, render, screen, within } from '@testing-library/svelte';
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
