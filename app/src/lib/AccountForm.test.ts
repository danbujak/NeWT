import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import AccountForm from './AccountForm.svelte';
import { blankAccount, choices, fakeCore } from './testing.ts';
import { waitFor } from '@testing-library/svelte';

afterEach(() => clearMocks());

test('adds an account with what is typed', async () => {
	const calls = fakeCore({
		account_form: blankAccount,
		form_choices: choices,
		save_account: 'acc-new'
	});
	const onSaved = vi.fn();
	render(AccountForm, { onSaved, onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New account' });
	expect(calls).toContainEqual({ cmd: 'account_form', args: { id: null } });
	expect(screen.getByLabelText('Default ownership %')).toHaveValue('100');
	expect(screen.queryByLabelText('Credit limit (optional)')).toBeNull();
	expect(screen.queryByRole('button', { name: 'Delete account…' })).toBeNull();

	expect(
		screen.getByText('Leave out the institution.')
	).toBeInTheDocument();
	await fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Example Savings' } });
	await fireEvent.change(screen.getByLabelText('Tax treatment'), {
		target: { value: 'tax-tfsa' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Add account' }));

	await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith('acc-new'));
	const saved = calls.find((c) => c.cmd === 'save_account')!.args.input as typeof blankAccount;
	expect(saved.name).toBe('Example Savings');
	expect(saved.tax_treatment_id).toBe('tax-tfsa');
});

test('a debt type shows the credit limit field', async () => {
	fakeCore({ account_form: blankAccount, form_choices: choices });
	render(AccountForm, { onSaved: vi.fn(), onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New account' });
	await fireEvent.change(screen.getByLabelText('Type'), { target: { value: 'type-card' } });
	expect(screen.getByLabelText('Credit limit (optional)')).toBeInTheDocument();
});

test("shows the core's message beside the field, and stays on the form", async () => {
	fakeCore({
		account_form: blankAccount,
		form_choices: choices,
		save_account: () => {
			throw { field: 'name', message: 'must not be empty' };
		}
	});
	const onSaved = vi.fn();
	render(AccountForm, { onSaved, onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New account' });
	await fireEvent.click(screen.getByRole('button', { name: 'Add account' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('must not be empty');
	expect(screen.getByLabelText('Name')).toHaveAttribute('aria-invalid', 'true');
	expect(onSaved).not.toHaveBeenCalled();
});

test('editing offers Delete account, which asks first', async () => {
	const calls = fakeCore({
		account_form: { ...blankAccount, id: 'acc-1', name: 'Mistake' },
		form_choices: choices,
		delete_account: null
	});
	const onDeleted = vi.fn();
	render(AccountForm, { id: 'acc-1', onSaved: vi.fn(), onCancel: vi.fn(), onDeleted });
	await screen.findByRole('form', { name: 'Edit account' });
	expect(screen.getByLabelText('Name')).toHaveValue('Mistake');

	await fireEvent.click(screen.getByRole('button', { name: 'Delete account…' }));
	expect(screen.getByText(/To keep history, close it instead/)).toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'delete_account')).toBe(false);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete account' }));
	await vi.waitFor(() => expect(onDeleted).toHaveBeenCalled());
	expect(calls).toContainEqual({ cmd: 'delete_account', args: { id: 'acc-1' } });
});

test('shows the asset class choice, the switch and the core\'s note, and sends them', async () => {
	let n = 0;
	const calls = fakeCore({
		account_form: blankAccount,
		form_choices: choices,
		classification_note: () => `Note ${++n}`,
		save_account: 'acc-new'
	});
	render(AccountForm, { onSaved: vi.fn(), onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New account' });
	expect(screen.getByRole('option', { name: "Use the type's default (Cash)" })).toBeInTheDocument();
	expect(screen.getByLabelText('Split by holdings')).toBeChecked();
	await waitFor(() => expect(screen.getByTestId('classification-note')).toHaveTextContent('Note 1'));

	await fireEvent.change(screen.getByLabelText('Asset class'), { target: { value: 'cl-us' } });
	await fireEvent.click(screen.getByLabelText('Split by holdings'));
	await waitFor(() => expect(screen.getByTestId('classification-note')).toHaveTextContent('Note 3'));
	const asked = calls.filter((c) => c.cmd === 'classification_note');
	expect((asked.at(-1)!.args.input as typeof blankAccount).asset_class_id).toBe('cl-us');
	expect((asked.at(-1)!.args.input as typeof blankAccount).classify_by_holdings).toBe(false);

	await fireEvent.click(screen.getByRole('button', { name: 'Add account' }));
	await waitFor(() => expect(calls.some((c) => c.cmd === 'save_account')).toBe(true));
	const saved = calls.find((c) => c.cmd === 'save_account')!.args.input as typeof blankAccount;
	expect(saved.asset_class_id).toBe('cl-us');
	expect(saved.classify_by_holdings).toBe(false);
});

test('a debt type hides the asset class fields', async () => {
	fakeCore({
		account_form: blankAccount,
		form_choices: choices,
		classification_note: 'Counts as Unclassified.'
	});
	render(AccountForm, { onSaved: vi.fn(), onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New account' });
	await fireEvent.change(screen.getByLabelText('Type'), { target: { value: 'type-card' } });
	expect(screen.queryByLabelText('Asset class')).toBeNull();
	expect(screen.queryByLabelText('Split by holdings')).toBeNull();
});

test('editing an asset account sends the typed cost basis', async () => {
	const calls = fakeCore({
		account_form: { ...blankAccount, id: 'acc-1', name: '12 Main St.', cost_basis: '400000' },
		form_choices: choices,
		save_account: 'acc-1'
	});
	render(AccountForm, { id: 'acc-1', onSaved: vi.fn(), onCancel: vi.fn() });
	const field = await screen.findByLabelText('Cost basis (optional)');
	expect(field).toHaveValue('400000');
	await fireEvent.input(field, { target: { value: '425,000' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await waitFor(() => expect(calls.some((c) => c.cmd === 'save_account')).toBe(true));
	const saved = calls.find((c) => c.cmd === 'save_account')!.args.input as typeof blankAccount;
	expect(saved.cost_basis).toBe('425,000');
});

test('cost basis waits for a first value, and a debt has none', async () => {
	fakeCore({ account_form: { ...blankAccount, id: 'acc-1' }, form_choices: choices });
	render(AccountForm, { id: 'acc-1', onSaved: vi.fn(), onCancel: vi.fn() });
	expect(await screen.findByLabelText('Cost basis (optional)')).toBeDisabled();
	expect(screen.getByText('Add a value first.')).toBeInTheDocument();
	await fireEvent.change(screen.getByLabelText('Type'), { target: { value: 'type-card' } });
	expect(screen.queryByLabelText('Cost basis (optional)')).toBeNull();
});

test('an open account form counts as unsaved, so Quit asks', async () => {
	const { unsavedHold } = await import('./unsaved.svelte.ts');
	fakeCore({ account_form: blankAccount, form_choices: choices });
	const before = unsavedHold.count;
	const { unmount } = render(AccountForm, { onSaved: vi.fn(), onCancel: vi.fn() });
	await vi.waitFor(() => expect(unsavedHold.count).toBe(before + 1));
	unmount();
	await vi.waitFor(() => expect(unsavedHold.count).toBe(before));
});

test('the + button adds a beneficiary row, and rows can be removed', async () => {
	const calls = fakeCore({
		account_form: blankAccount,
		form_choices: choices,
		save_account: 'acc-new'
	});
	const onSaved = vi.fn();
	render(AccountForm, { onSaved, onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New account' });
	expect(screen.queryByLabelText('Relationship')).toBeNull();

	const add = screen.getByRole('button', { name: '+ Add beneficiary' });
	await fireEvent.click(add);
	await fireEvent.click(add);
	const [first, second] = screen.getAllByLabelText('Relationship');
	await fireEvent.input(first, { target: { value: 'Spouse' } });
	await fireEvent.input(second, { target: { value: 'Child' } });
	await fireEvent.input(screen.getAllByLabelText('%')[1], { target: { value: '40' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Remove beneficiary 1' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Add account' }));

	await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
	const saved = calls.find((c) => c.cmd === 'save_account')!.args.input as typeof blankAccount;
	expect(saved.beneficiaries).toEqual([{ name: '', relationship: 'Child', percent: '40' }]);
});
