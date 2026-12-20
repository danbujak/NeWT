import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import EntryForm from './EntryForm.svelte';
import { choices, fakeCore, newEntry } from './testing.ts';

afterEach(() => clearMocks());

function setup(saveEntry: unknown) {
	const calls = fakeCore({ entry_form: newEntry, form_choices: choices, save_entry: saveEntry });
	const onSaved = vi.fn();
	const onCancel = vi.fn();
	render(EntryForm, { accountId: 'acc-broker', onSaved, onCancel });
	return { calls, onSaved, onCancel };
}

test('starts with the parts the core suggests, and saves what is typed', async () => {
	const { calls, onSaved } = setup('ent-new');
	await screen.findByRole('form', { name: 'New entry' });
	expect(screen.getByLabelText('Date')).toHaveValue('2026-12-20');
	expect(screen.getByLabelText('Book value (optional)')).toBeInTheDocument();
	const amounts = screen.getAllByLabelText('Amount');
	expect(amounts).toHaveLength(2);

	await fireEvent.input(amounts[0], { target: { value: '150.25' } });
	await fireEvent.input(amounts[1], { target: { value: '1,200' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));

	await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith('ent-new'));
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof newEntry.input;
	expect(saved.parts.map((p) => p.amount)).toEqual(['150.25', '1,200']);
	expect(saved.account_id).toBe('acc-broker');
	expect(saved.id).toBe('');
});

test('parts can be added and removed', async () => {
	setup('ent-new');
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: '+ Add part' }));
	expect(screen.getAllByLabelText('Amount')).toHaveLength(3);
	await fireEvent.click(screen.getAllByRole('button', { name: 'Remove' })[0]);
	expect(screen.getAllByLabelText('Amount')).toHaveLength(2);
});

test("shows the core's message beside the part it names", async () => {
	const { onSaved } = setup(() => {
		throw { field: 'parts.1.amount', message: 'enter an amount' };
	});
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('enter an amount');
	expect(screen.getAllByLabelText('Amount')[1]).toHaveAttribute('aria-invalid', 'true');
	expect(screen.getAllByLabelText('Amount')[0]).not.toHaveAttribute('aria-invalid');
	expect(onSaved).not.toHaveBeenCalled();
});

test('a debt has no book value field', async () => {
	fakeCore({
		entry_form: { ...newEntry, book_value_allowed: false },
		form_choices: choices
	});
	render(EntryForm, { accountId: 'acc-card', onSaved: vi.fn(), onCancel: vi.fn() });
	await screen.findByRole('form', { name: 'New entry' });
	expect(screen.queryByLabelText('Book value (optional)')).toBeNull();
});

test('an error for a field the form does not show still appears', async () => {
	setup(() => {
		throw { field: 'checkin_id', message: "the check-in doesn't exist" };
	});
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	expect(await screen.findByRole('alert')).toHaveTextContent("the check-in doesn't exist");
});
