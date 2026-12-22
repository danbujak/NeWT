import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import ListsManager from './ListsManager.svelte';
import { fakeCore, listsScreen } from './testing.ts';

afterEach(() => clearMocks());

const rowOf = (name: string) => screen.getByText(name, { selector: 'b' }).closest('tr')!;

test('shows both lists in order with labels and counts', async () => {
	fakeCore({ lists_screen: listsScreen });
	render(ListsManager);
	await screen.findByText('Investment');
	const cards = screen.getAllByRole('heading', { level: 2 });
	expect(cards.map((h) => h.textContent)).toEqual(['Account types', 'Tax treatments']);
	expect(rowOf('Cash')).toHaveTextContent('Asset');
	expect(rowOf('Cash')).toHaveTextContent('Cash');
	expect(rowOf('Cash')).toHaveTextContent('2');
	expect(rowOf('Mortgage')).toHaveTextContent('Liability');
	expect(rowOf('Mortgage')).toHaveTextContent('None');
	expect(rowOf('TFSA')).toHaveTextContent('Tax free');
	expect(rowOf('Unregistered')).toHaveTextContent('None');
});

test('Up is disabled on the first row and Down on the last, in both lists', async () => {
	fakeCore({ lists_screen: listsScreen });
	render(ListsManager);
	await screen.findByText('Investment');
	for (const [first, last] of [
		['Cash', 'Mortgage'],
		['TFSA', 'Unregistered']
	]) {
		expect(within(rowOf(first)).getByRole('button', { name: `Move ${first} up` })).toBeDisabled();
		expect(within(rowOf(first)).getByRole('button', { name: `Move ${first} down` })).toBeEnabled();
		expect(within(rowOf(last)).getByRole('button', { name: `Move ${last} down` })).toBeDisabled();
	}
});

test('adds a type, and shows a field error inside the add form', async () => {
	let n = 0;
	const calls = fakeCore({
		lists_screen: listsScreen,
		save_account_type: () => {
			n += 1;
			if (n > 1)
				throw {
					field: 'name',
					message: 'there is already a type called "Boat"'
				};
			return 'ty-new';
		}
	});
	render(ListsManager);
	await screen.findByText('Investment');
	const form = screen.getByRole('form', { name: 'Add a type' });
	await fireEvent.input(within(form).getByLabelText('Name'), {
		target: { value: 'Boat' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Add type' }));
	await screen.findByText('Investment');
	expect(calls).toContainEqual({
		cmd: 'save_account_type',
		args: {
			input: {
				id: '',
				name: 'Boat',
				category: 'asset',
				default_part_kind: 'other',
				default_class_id: ''
			}
		}
	});
	expect(calls.filter((c) => c.cmd === 'lists_screen').length).toBe(2);
	// The form empties once the reload is done and it can be used again.
	await waitFor(() => expect(within(form).getByLabelText('Name')).toHaveValue(''));

	await fireEvent.input(within(form).getByLabelText('Name'), {
		target: { value: 'Boat' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Add type' }));
	expect(await within(form).findByRole('alert')).toHaveTextContent('already a type');
});

test('a type in use shows its category as text; an unused one has a choice', async () => {
	const calls = fakeCore({
		lists_screen: listsScreen,
		save_account_type: 'ty-cash'
	});
	render(ListsManager);
	await screen.findByText('Investment');
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Cash' }));
	let form = screen.getByRole('form', { name: 'Edit type' });
	expect(within(form).queryByLabelText('Category')).toBeNull();
	expect(form).toHaveTextContent("it can't change between asset and liability");
	await fireEvent.input(within(form).getByLabelText('Name'), {
		target: { value: 'Everyday' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await screen.findByText('Investment');
	expect(calls).toContainEqual({
		cmd: 'save_account_type',
		args: {
			input: {
				id: 'ty-cash',
				name: 'Everyday',
				category: 'asset',
				default_part_kind: 'cash',
				default_class_id: 'cl-cash'
			}
		}
	});

	await fireEvent.click(screen.getByRole('button', { name: 'Edit Mortgage' }));
	form = screen.getByRole('form', { name: 'Edit type' });
	expect(within(form).getByLabelText('Category')).toBeInTheDocument();
	await fireEvent.click(within(form).getByRole('button', { name: 'Cancel' }));
	expect(screen.queryByRole('form', { name: 'Edit type' })).toBeNull();
	expect(rowOf('Mortgage')).toBeInTheDocument();
});

test('only one row is edited at a time across both cards', async () => {
	fakeCore({ lists_screen: listsScreen });
	render(ListsManager);
	await screen.findByText('Investment');
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Cash' }));
	expect(screen.getByRole('form', { name: 'Edit type' })).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Edit TFSA' }));
	expect(screen.queryByRole('form', { name: 'Edit type' })).toBeNull();
	expect(screen.getByRole('form', { name: 'Edit tax treatment' })).toBeInTheDocument();
});

test('delete asks in the row, and a refused delete shows at the top of the card', async () => {
	const calls = fakeCore({
		lists_screen: listsScreen,
		delete_account_type: () => {
			throw {
				field: null,
				message: '2 accounts use this type (closed accounts count too)'
			};
		}
	});
	render(ListsManager);
	await screen.findByText('Investment');
	await fireEvent.click(screen.getByRole('button', { name: 'Delete Cash' }));
	expect(screen.getByText(/Delete Cash\?/)).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(calls.some((c) => c.cmd === 'delete_account_type')).toBe(false);

	await fireEvent.click(screen.getByRole('button', { name: 'Delete Cash' }));
	await fireEvent.click(screen.getByRole('button', { name: /^Delete$/ }));
	expect(await screen.findByRole('alert')).toHaveTextContent('2 accounts use this type');
	expect(calls).toContainEqual({
		cmd: 'delete_account_type',
		args: { id: 'ty-cash' }
	});
});

test('move down sends the direction and reloads', async () => {
	const calls = fakeCore({
		lists_screen: listsScreen,
		move_account_type: null
	});
	render(ListsManager);
	await screen.findByText('Investment');
	await fireEvent.click(screen.getByRole('button', { name: 'Move Cash down' }));
	await screen.findByText('Investment');
	expect(calls).toContainEqual({
		cmd: 'move_account_type',
		args: { id: 'ty-cash', direction: 'down' }
	});
	expect(calls.filter((c) => c.cmd === 'lists_screen').length).toBe(2);
});

test('tax treatments add, edit, move and delete send their own commands', async () => {
	const calls = fakeCore({
		lists_screen: listsScreen,
		save_tax_treatment: 'tx-new',
		move_tax_treatment: null,
		delete_tax_treatment: null
	});
	render(ListsManager);
	await screen.findByText('Investment');
	const form = screen.getByRole('form', { name: 'Add a tax treatment' });
	await fireEvent.input(within(form).getByLabelText('Name'), {
		target: { value: 'FHSA' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Add tax treatment' }));
	await waitFor(() =>
		expect(within(form).getByRole('button', { name: 'Add tax treatment' })).toBeEnabled()
	);
	expect(calls).toContainEqual({
		cmd: 'save_tax_treatment',
		args: { input: { id: '', name: 'FHSA', tax_class: 'taxable' } }
	});

	await fireEvent.click(screen.getByRole('button', { name: 'Edit TFSA' }));
	const edit = screen.getByRole('form', { name: 'Edit tax treatment' });
	await fireEvent.click(within(edit).getByRole('button', { name: 'Save' }));
	await waitFor(() =>
		expect(screen.queryByRole('form', { name: 'Edit tax treatment' })).toBeNull()
	);
	await waitFor(() =>
		expect(screen.getByRole('button', { name: 'Move Unregistered up' })).toBeEnabled()
	);
	expect(calls).toContainEqual({
		cmd: 'save_tax_treatment',
		args: { input: { id: 'tx-tfsa', name: 'TFSA', tax_class: 'tax_free' } }
	});

	await fireEvent.click(screen.getByRole('button', { name: 'Move Unregistered up' }));
	await waitFor(() =>
		expect(screen.getByRole('button', { name: 'Move Unregistered up' })).toBeEnabled()
	);
	expect(calls).toContainEqual({
		cmd: 'move_tax_treatment',
		args: { id: 'tx-unr', direction: 'up' }
	});

	await fireEvent.click(screen.getByRole('button', { name: 'Delete Unregistered' }));
	await fireEvent.click(screen.getByRole('button', { name: /^Delete$/ }));
	await screen.findByText('Investment');
	expect(calls).toContainEqual({
		cmd: 'delete_tax_treatment',
		args: { id: 'tx-unr' }
	});
});

test('a failed load shows its message', async () => {
	fakeCore({
		lists_screen: () => {
			throw { field: null, message: 'the database is locked' };
		}
	});
	render(ListsManager);
	expect(await screen.findByRole('alert')).toHaveTextContent('the database is locked');
});

test("a type's default class shows in its row and is saved from the edit form", async () => {
	const calls = fakeCore({ lists_screen: listsScreen, save_account_type: 'ty-inv' });
	render(ListsManager);
	await screen.findByText('Investment');
	expect(rowOf('Cash')).toHaveTextContent('Cash');
	expect(
		screen.getByText(/counts in its type's default class, or as Unclassified/)
	).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Investment' }));
	const form = screen.getByRole('form', { name: 'Edit type' });
	await fireEvent.change(within(form).getByLabelText('Default class'), {
		target: { value: 'cl-us' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await screen.findByText('Investment');
	const saved = calls.find((c) => c.cmd === 'save_account_type')!.args.input as Record<
		string,
		string
	>;
	expect(saved.default_class_id).toBe('cl-us');
});

test("a refused default class shows beside the Default class field", async () => {
	fakeCore({
		lists_screen: listsScreen,
		save_account_type: () => {
			throw { field: 'default_class_id', message: "the asset class doesn't exist" };
		}
	});
	render(ListsManager);
	await screen.findByText('Investment');
	await fireEvent.click(screen.getByRole('button', { name: 'Edit Investment' }));
	const form = screen.getByRole('form', { name: 'Edit type' });
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	expect(await within(form).findByRole('alert')).toHaveTextContent("asset class doesn't exist");
});
