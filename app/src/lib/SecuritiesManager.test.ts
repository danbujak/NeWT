import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import SecuritiesManager from './SecuritiesManager.svelte';
import { fakeCore, securitiesScreen } from './testing.ts';

afterEach(() => clearMocks());

const rowOf = (name: string) => screen.getByText(name, { selector: 'b' }).closest('tr')!;

test('shows classes as a tree and securities with their class, kind and holdings', async () => {
	fakeCore({ securities_screen: securitiesScreen });
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	expect(rowOf('US equity')).toHaveTextContent('1 security, 1 account');
	expect(rowOf('Equities')).toHaveTextContent('Nothing');
	expect(rowOf('Example US Equity ETF')).toHaveTextContent('EXA · TSX');
	expect(rowOf('Example US Equity ETF')).toHaveTextContent('Equities / US equity');
	expect(rowOf('Example US Equity ETF')).toHaveTextContent('4');
	expect(rowOf('CAD cash')).toHaveTextContent('none');
	expect(rowOf('CAD cash')).toHaveTextContent('None');
});

test('Up is disabled on the first sibling and Down on the last', async () => {
	fakeCore({ securities_screen: securitiesScreen });
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	expect(within(rowOf('Equities')).getByRole('button', { name: 'Move Equities up' })).toBeDisabled();
	expect(within(rowOf('Equities')).getByRole('button', { name: 'Move Equities down' })).toBeEnabled();
	expect(within(rowOf('Cash')).getByRole('button', { name: 'Move Cash down' })).toBeDisabled();
	expect(within(rowOf('US equity')).getByRole('button', { name: 'Move US equity up' })).toBeDisabled();
});

test('adds a class and shows a field error beside it', async () => {
	let n = 0;
	const calls = fakeCore({
		securities_screen: securitiesScreen,
		save_asset_class: () => {
			if (++n > 1) throw { field: 'name', message: '"Gold" is already an asset class' };
			return 'cl-gold';
		}
	});
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	const form = screen.getByRole('form', { name: 'Add a class' });
	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Gold' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Add class' }));
	await waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'securities_screen').length).toBe(2)
	);
	expect(calls).toContainEqual({
		cmd: 'save_asset_class',
		args: { input: { id: '', name: 'Gold', parent_id: '' } }
	});
	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Gold' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Add class' }));
	expect(await within(form).findByRole('alert')).toHaveTextContent('already an asset class');
});

test('only one row is edited at a time and a class with children stays top level', async () => {
	fakeCore({ securities_screen: securitiesScreen });
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Equities' }));
	const form = screen.getByRole('form', { name: 'Edit class' });
	expect(form).toHaveTextContent('A class with classes below it must stay top level.');
	expect(within(form).getAllByRole('option').map((o) => o.textContent)).toEqual(['Top level']);
	await fireEvent.click(screen.getByRole('button', { name: 'Edit CAD cash' }));
	expect(screen.queryByRole('form', { name: 'Edit class' })).toBeNull();
	expect(screen.getAllByRole('form', { name: /Edit/ })).toHaveLength(1);
});

test('delete asks in the row and shows the core refusal at the top of the card', async () => {
	const calls = fakeCore({
		securities_screen: securitiesScreen,
		delete_asset_class: () => {
			throw {
				field: null,
				message: "Can't delete US equity: 1 security uses this class: move it to another class first."
			};
		}
	});
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	await fireEvent.click(screen.getByRole('button', { name: 'Delete US equity' }));
	expect(rowOf('US equity')).toHaveTextContent('Delete US equity?');
	await fireEvent.click(within(rowOf('US equity')).getByRole('button', { name: 'Delete' }));
	expect(await screen.findByRole('alert')).toHaveTextContent("Can't delete US equity");
	expect(calls).toContainEqual({ cmd: 'delete_asset_class', args: { id: 'cl-us' } });
});

test('a cash kind starts on the Cash class and hides symbol and exchange', async () => {
	const calls = fakeCore({ securities_screen: securitiesScreen, save_security: 'sec-new' });
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	const form = screen.getByRole('form', { name: 'Add a security' });
	expect(within(form).getByLabelText('Class')).toHaveValue('');
	expect(within(form).getByLabelText(/Symbol/)).toBeInTheDocument();
	await fireEvent.change(within(form).getByLabelText('Kind'), { target: { value: 'currency' } });
	expect(within(form).getByLabelText('Class')).toHaveValue('cl-cash');
	expect(within(form).queryByLabelText(/Symbol/)).toBeNull();
	await fireEvent.input(within(form).getByLabelText('Currency'), { target: { value: 'EUR' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Add security' }));
	await waitFor(() => expect(calls.some((c) => c.cmd === 'save_security')).toBe(true));
	expect(calls.find((c) => c.cmd === 'save_security')!.args.input).toMatchObject({
		id: '',
		kind: 'currency',
		currency: 'EUR',
		class_id: 'cl-cash'
	});
});

test('a security in use shows kind and currency as text but lets the name change', async () => {
	const calls = fakeCore({ securities_screen: securitiesScreen, save_security: 'sec-exa' });
	render(SecuritiesManager);
	await screen.findByText('Example US Equity ETF');
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Example US Equity ETF' }));
	const form = screen.getByRole('form', { name: 'Edit security' });
	expect(form).toHaveTextContent("Used by 4 holdings; kind and currency can't change.");
	expect(within(form).queryByLabelText('Kind')).toBeNull();
	expect(within(form).queryByLabelText('Currency')).toBeNull();
	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Renamed' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await waitFor(() => expect(calls.some((c) => c.cmd === 'save_security')).toBe(true));
	expect(calls.find((c) => c.cmd === 'save_security')!.args.input).toMatchObject({
		id: 'sec-exa',
		name: 'Renamed',
		currency: 'USD',
		kind: 'invested'
	});
});
