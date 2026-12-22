import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import EntryForm from './EntryForm.svelte';
import { choices, fakeCore, newEntry } from './testing.ts';

afterEach(() => clearMocks());

function setup(saveEntry: unknown) {
	const calls = fakeCore({
		entry_form: newEntry,
		form_choices: choices,
		save_entry: saveEntry
	});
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
	expect(saved.balances.map((p) => p.amount)).toEqual(['150.25', '1,200']);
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
		throw { field: 'balances.1.amount', message: 'enter an amount' };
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
	render(EntryForm, {
		accountId: 'acc-card',
		onSaved: vi.fn(),
		onCancel: vi.fn()
	});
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

import { holdingsEntry, holdingsPreview } from './testing.ts';
import { waitFor } from '@testing-library/svelte';

function holdingsSetup(form = holdingsEntry, extra: Record<string, unknown> = {}) {
	const calls = fakeCore({
		entry_form: form,
		form_choices: choices,
		holdings_preview: holdingsPreview,
		save_entry: 'ent-new',
		...extra
	});
	const onSaved = vi.fn();
	render(EntryForm, {
		accountId: 'acc-broker',
		entryId: form === holdingsEntry ? null : 'ent-1',
		onSaved,
		onCancel: vi.fn()
	});
	return { calls, onSaved };
}

test('a form that opens in holdings mode shows the holdings table, the live balance, and sends no parts', async () => {
	const { calls, onSaved } = holdingsSetup();
	await screen.findByRole('heading', { name: /Holdings/ }).catch(() => {});
	await screen.findByLabelText('Value 1');
	expect(screen.queryByLabelText('Amount')).toBeNull();
	await waitFor(() =>
		expect(screen.getByTestId('holdings-preview')).toHaveTextContent(
			'Balance: Invested 14,000.00 USD, Cash 1,000.00 CAD'
		)
	);
	await fireEvent.input(screen.getByLabelText('Value 1'), {
		target: { value: '14,000' }
	});
	await fireEvent.input(screen.getByLabelText('Value 2'), {
		target: { value: '1000' }
	});
	await waitFor(() => {
		const asked = calls.filter((c) => c.cmd === 'holdings_preview');
		expect((asked.at(-1)!.args.holdings as { value: string }[]).map((h) => h.value)).toEqual([
			'14,000',
			'1000'
		]);
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith('ent-new'));
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof holdingsEntry.input;
	expect(saved.balances).toEqual([]);
	expect(saved.holdings.map((h) => h.security_id)).toEqual(['sec-exa', 'sec-cad']);
});

test('switching a parts entry to holdings asks first and drops the typed parts', async () => {
	const { calls } = holdingsSetup(newEntry);
	await screen.findByRole('form', { name: 'Edit entry' });
	await fireEvent.input(screen.getAllByLabelText('Amount')[0], {
		target: { value: '5' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Enter as holdings instead' }));
	expect(
		screen.getByText('Enter holdings instead? The balance will be their total, replacing the amount typed above.')
	).toBeInTheDocument();
	await fireEvent.click(
		within(screen.getByText(/Enter holdings instead\?/)).getByRole('button', { name: 'Cancel' })
	);
	expect(screen.getAllByLabelText('Amount')).toHaveLength(2);
	await fireEvent.click(screen.getByRole('button', { name: 'Enter as holdings instead' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings' }));
	await screen.findByLabelText('Value 1');
	expect(screen.queryByLabelText('Amount')).toBeNull();
	await fireEvent.click(screen.getByRole('button', { name: 'Enter as parts instead' }));
	expect(screen.getAllByLabelText('Amount')).toHaveLength(2);
	expect(calls.some((c) => c.cmd === 'save_entry')).toBe(false);
});

test('Stop tracking holdings asks in place, calls the core, and reopens in parts mode', async () => {
	let cleared = false;
	const saved = {
		...holdingsEntry,
		input: { ...holdingsEntry.input, id: 'ent-1' }
	};
	const calls = fakeCore({
		entry_form: () =>
			cleared ? { ...newEntry, input: { ...newEntry.input, id: 'ent-1' } } : saved,
		form_choices: choices,
		holdings_preview: holdingsPreview,
		clear_entry_holdings: () => {
			cleared = true;
		}
	});
	render(EntryForm, {
		accountId: 'acc-broker',
		entryId: 'ent-1',
		onSaved: vi.fn(),
		onCancel: vi.fn()
	});
	await screen.findByLabelText('Value 1');
	await fireEvent.click(
		screen.getByRole('button', {
			name: 'Stop tracking holdings for this entry'
		})
	);
	expect(
		screen.getByText('The entry keeps its balance but no longer lists what it holds. Continue?')
	).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
	await waitFor(() => expect(screen.getAllByLabelText('Amount')).toHaveLength(2));
	expect(calls).toContainEqual({
		cmd: 'clear_entry_holdings',
		args: { id: 'ent-1' }
	});
});

test("shows the core's message beside the holding row it names", async () => {
	holdingsSetup(holdingsEntry, {
		save_entry: () => {
			throw { field: 'holdings.1.value', message: 'enter an amount' };
		}
	});
	await screen.findByLabelText('Value 1');
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('enter an amount');
	expect(screen.getByLabelText('Value 2')).toHaveAttribute('aria-invalid', 'true');
});

test('a debt offers no holdings mode', async () => {
	fakeCore({
		entry_form: { ...newEntry, can_use_holdings: false },
		form_choices: choices
	});
	render(EntryForm, {
		accountId: 'acc-broker',
		onSaved: vi.fn(),
		onCancel: vi.fn()
	});
	await screen.findByRole('form', { name: 'New entry' });
	expect(screen.queryByRole('button', { name: 'Paste holdings' })).toBeNull();
	expect(screen.queryByRole('button', { name: 'Enter as holdings instead' })).toBeNull();
});

test('switching to holdings and back puts the typed parts back', async () => {
	holdingsSetup(newEntry);
	await screen.findByRole('form', { name: 'Edit entry' });
	await fireEvent.input(screen.getAllByLabelText('Amount')[0], { target: { value: '5' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Enter as holdings instead' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings' }));
	await screen.findByLabelText('Value 1');
	await fireEvent.click(screen.getByRole('button', { name: 'Enter as parts instead' }));
	const amounts = screen.getAllByLabelText('Amount');
	expect(amounts).toHaveLength(2);
	expect(amounts[0]).toHaveValue('5');
});

import { pasteApplied, pasteReview } from './testing.ts';

test('pasting holdings replaces the lines and refreshes the balance, saving nothing', async () => {
	const { calls, onSaved } = holdingsSetup(holdingsEntry, {
		holdings_paste_prompt: 'P',
		read_pasted_holdings: pasteReview,
		apply_pasted_holdings: pasteApplied
	});
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: 'Paste holdings' }));
	await fireEvent.input(screen.getByLabelText('Pasted holdings'), { target: { value: '{}' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Read it' }));
	await fireEvent.change(await screen.findByLabelText('Class for line 2'), {
		target: { value: 'cls-cash' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Fill the holdings' }));
	await waitFor(() => expect(screen.getAllByLabelText(/^Value \d/)).toHaveLength(2));
	expect((screen.getByLabelText('Value 1') as HTMLInputElement).value).toBe('5000');
	expect(screen.getByLabelText('Security 2')).toHaveValue('sec-new');
	expect(onSaved).not.toHaveBeenCalled();
	expect(calls.some((c) => c.cmd === 'save_entry')).toBe(false);
	await waitFor(() => {
		const asked = calls.filter((c) => c.cmd === 'holdings_preview');
		expect((asked.at(-1)!.args.holdings as unknown[]).length).toBe(2);
	});
});

test('Paste holdings in parts mode asks first, then opens the panel in holdings mode', async () => {
	holdingsSetup(newEntry);
	await screen.findByRole('form');
	await fireEvent.click(screen.getByRole('button', { name: 'Paste holdings' }));
	expect(
		screen.getByText('Enter holdings instead? The balance will be their total, replacing the amount typed above.')
	).toBeInTheDocument();
	expect(screen.queryByLabelText('Pasted holdings')).not.toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings' }));
	expect(await screen.findByLabelText('Pasted holdings')).toBeInTheDocument();
	expect(screen.getByText('Holdings')).toBeInTheDocument();
});

test('opened from Update it asks the core for the form started from the latest entry, with the typed amount', async () => {
	const calls = fakeCore({
		entry_form_from_update: newEntry,
		form_choices: choices,
		save_entry: 'ent-new'
	});
	render(EntryForm, {
		accountId: 'acc-broker',
		fromUpdate: true,
		amount: '1,250',
		onSaved: vi.fn(),
		onCancel: vi.fn()
	});
	await screen.findByRole('form', { name: 'New entry' });
	expect(calls.find((c) => c.cmd === 'entry_form_from_update')!.args).toEqual({
		accountId: 'acc-broker',
		amount: '1,250'
	});
	expect(calls.some((c) => c.cmd === 'entry_form')).toBe(false);
});

test('Add entry (not from Update) still asks for the empty new-entry form', async () => {
	const { calls } = setup('ent-new');
	await screen.findByRole('form', { name: 'New entry' });
	expect(calls.some((c) => c.cmd === 'entry_form')).toBe(true);
	expect(calls.some((c) => c.cmd === 'entry_form_from_update')).toBe(false);
});

test('Statement total shows the core check as it is typed and never blocks Save', async () => {
	const { calls, onSaved } = holdingsSetup(holdingsEntry, {
		statement_check: (args: Record<string, unknown>) =>
			args.statementTotal === '15,000'
				? { state: 'matches', difference: null, message: 'Matches the statement' }
				: {
						state: 'short',
						difference: { amount: '200', currency: 'CAD', text: '200.00' },
						message: 'Holdings are 200.00 CAD short of the statement'
					}
	});
	await screen.findByLabelText('Value 1');
	expect(screen.queryByTestId('statement-check')).toBeNull();
	await fireEvent.input(screen.getByLabelText('Statement total (optional)'), {
		target: { value: '15,200' }
	});
	expect(await screen.findByTestId('statement-check')).toHaveTextContent(
		'Holdings are 200.00 CAD short of the statement'
	);
	const asked = calls.filter((c) => c.cmd === 'statement_check').at(-1)!.args;
	expect(asked.statementTotal).toBe('15,200');
	expect(asked.accountId).toBe('acc-broker');
	await fireEvent.input(screen.getByLabelText('Statement total (optional)'), {
		target: { value: '15,000' }
	});
	await waitFor(() =>
		expect(screen.getByTestId('statement-check')).toHaveTextContent('Matches the statement')
	);
	// A short holdings total never stops a save, and the typed total isn't sent.
	await fireEvent.input(screen.getByLabelText('Statement total (optional)'), {
		target: { value: '99' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith('ent-new'));
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as Record<string, unknown>;
	expect(JSON.stringify(saved)).not.toContain('statement');
});

test("a statement total the core can't read shows beside its field", async () => {
	holdingsSetup(holdingsEntry, {
		statement_check: () => {
			throw { field: 'statement_total', message: "that isn't a number" };
		}
	});
	await screen.findByLabelText('Value 1');
	await fireEvent.input(screen.getByLabelText('Statement total (optional)'), {
		target: { value: 'abc' }
	});
	expect(await screen.findByRole('alert')).toHaveTextContent("that isn't a number");
	expect(screen.getByLabelText('Statement total (optional)')).toHaveAttribute(
		'aria-invalid',
		'true'
	);
});

test('a paste with a statement total fills the field', async () => {
	holdingsSetup(holdingsEntry, {
		holdings_paste_prompt: 'P',
		read_pasted_holdings: pasteReview,
		apply_pasted_holdings: { ...pasteApplied, statement_total: '5000.00' },
		statement_check: { state: 'matches', difference: null, message: 'Matches the statement' }
	});
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: 'Paste holdings' }));
	await fireEvent.input(screen.getByLabelText('Pasted holdings'), { target: { value: '{}' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Read it' }));
	await fireEvent.change(await screen.findByLabelText('Class for line 2'), {
		target: { value: 'cls-cash' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Fill the holdings' }));
	await waitFor(() =>
		expect(screen.getByLabelText('Statement total (optional)')).toHaveValue('5000.00')
	);
});
