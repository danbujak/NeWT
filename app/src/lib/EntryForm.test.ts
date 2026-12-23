import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import EntryForm from './EntryForm.svelte';
import { choices, fakeCore, newEntry, securitiesScreen } from './testing.ts';

afterEach(() => clearMocks());

const balanceFields = () => screen.queryAllByLabelText(/^(Balance|Cash|Invested) \(/);

const noStatement = {
	state: 'none',
	difference: null,
	message: '',
	total: { amount: '15000', currency: 'CAD', text: '15,000.00' },
	totals_by_currency: []
};

async function pickManual() {
	await fireEvent.click(await screen.findByRole('button', { name: 'Manual input' }));
	// Choosing may first ask the core for the latest entry.
	await screen.findByRole('form');
}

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

test('starts with the balances the core suggests, and saves what is typed', async () => {
	const { calls, onSaved } = setup('ent-new');
	await screen.findByRole('form', { name: 'New entry' });
	expect(screen.getByLabelText('Date')).toHaveValue('2026-12-20');
	const amounts = balanceFields();
	expect(amounts).toHaveLength(2);
	expect(screen.queryByRole('button', { name: /Add part/ })).toBeNull();

	await fireEvent.input(amounts[0], { target: { value: '150.25' } });
	await fireEvent.input(amounts[1], { target: { value: '1,200' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));

	await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith('ent-new'));
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof newEntry.input;
	expect(saved.balances.map((p) => p.amount)).toEqual(['150.25', '1,200']);
	expect(saved.account_id).toBe('acc-broker');
	expect(saved.id).toBe('');
});

test('several balances can be removed but not added to, and one is just Balance', async () => {
	setup('ent-new');
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: 'Remove Cash (USD)' }));
	expect(screen.getByLabelText('Balance (USD)')).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: /^Remove/ })).toBeNull();
});

test('the currency picked for a balance is the one saved', async () => {
	const { calls, onSaved } = setup('ent-new');
	await screen.findByRole('form', { name: 'New entry' });
	const pickers = screen.getAllByLabelText('Currency');
	await fireEvent.change(pickers[0], { target: { value: 'CAD' } });
	expect(screen.getByLabelText('Cash (CAD)')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));

	await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof newEntry.input;
	expect(saved.balances.map((p) => p.currency)).toEqual(['CAD', 'USD']);
});

test("shows the core's message beside the balance it names", async () => {
	const { onSaved } = setup(() => {
		throw { field: 'balances.1.amount', message: 'enter an amount' };
	});
	await screen.findByRole('form', { name: 'New entry' });
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('enter an amount');
	expect(balanceFields()[1]).toHaveAttribute('aria-invalid', 'true');
	expect(balanceFields()[0]).not.toHaveAttribute('aria-invalid');
	expect(onSaved).not.toHaveBeenCalled();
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
		entry_form_from_update: form,
		statement_check: noStatement,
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

test('a new entry on a holdings account offers two ways in; Manual lists the holdings', async () => {
	const { calls, onSaved } = holdingsSetup();
	expect(await screen.findByRole('button', { name: 'JSON input' })).toBeInTheDocument();
	expect(screen.queryByRole('form')).toBeNull();
	await pickManual();
	await screen.findByLabelText('Value 1');
	expect(balanceFields()).toHaveLength(0);
	await waitFor(() =>
		expect(screen.getByTestId('holdings-total')).toHaveTextContent('15,000.00 CAD')
	);
	expect(screen.getByTestId('statement-check')).toHaveTextContent('No statement total entered yet');
	expect(screen.getByTestId('statement-check')).toHaveClass('yellow');
	expect(calls.some((c) => c.cmd === 'entry_form_from_update')).toBe(true);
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

test('one balance can switch to holdings and back, keeping what was typed', async () => {
	const { calls } = holdingsSetup(newEntry);
	await screen.findByRole('form', { name: 'Edit entry' });
	await fireEvent.input(balanceFields()[0], { target: { value: '5' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings instead' }));
	const cancel = screen.getByRole('button', { name: 'Cancel' });
	// Cancel is coloured apart from Save (spec 007).
	expect(cancel.classList).toContain('cancel');
	await fireEvent.click(cancel);
	expect(balanceFields()[0]).toHaveValue('5');
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings instead' }));
	await pickManual();
	expect(
		screen.getByText('Saving replaces the balance (Cash 5 USD) with these holdings.')
	).toBeInTheDocument();
	await fireEvent.input(screen.getByLabelText('Value 1'), { target: { value: '7' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Use one balance instead' }));
	expect(balanceFields()[0]).toHaveValue('5');
	expect(screen.getByText('Saving replaces the holdings with this balance.')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings instead' }));
	await pickManual();
	expect(screen.getByLabelText('Value 1')).toHaveValue('7');
	expect(calls.some((c) => c.cmd === 'save_entry')).toBe(false);
});

test('JSON input on a one-balance account pastes straight into holdings', async () => {
	holdingsSetup(newEntry, {
		holdings_paste_prompt: 'P',
		read_pasted_holdings: pasteReview,
		apply_pasted_holdings: { ...pasteApplied, statement_total: '5000.00' }
	});
	await screen.findByRole('form');
	await fireEvent.click(screen.getByRole('button', { name: 'Use holdings instead' }));
	await fireEvent.click(screen.getByRole('button', { name: 'JSON input' }));
	await fillFromPaste();
	await waitFor(() => expect(screen.getAllByLabelText(/^Value \d/)).toHaveLength(2));
	expect(screen.getByLabelText('Statement total')).toHaveValue('5000.00');
});

test('adding a security from the entry form does not save the entry', async () => {
	const { calls } = holdingsSetup(holdingsEntry, {
		securities_screen: securitiesScreen,
		save_security: 'sec-new'
	});
	await pickManual();
	await fireEvent.change(screen.getByLabelText('Security 1'), { target: { value: '__new__' } });
	const fresh = await screen.findByRole('form', { name: 'New security' });
	expect(within(fresh).getByLabelText('Currency')).toHaveValue('USD');
	await fireEvent.click(within(fresh).getByRole('button', { name: 'Add security' }));
	await waitFor(() => expect(screen.queryByRole('form', { name: 'New security' })).toBeNull());
	expect(calls.some((c) => c.cmd === 'save_security')).toBe(true);
	expect(calls.some((c) => c.cmd === 'save_entry')).toBe(false);
});

test('Stop tracking holdings asks in place, calls the core, and reopens in parts mode', async () => {
	let cleared = false;
	const saved = {
		...holdingsEntry,
		tracks_holdings: true,
		input: { ...holdingsEntry.input, id: 'ent-1' }
	};
	const calls = fakeCore({
		entry_form: () =>
			cleared ? { ...newEntry, input: { ...newEntry.input, id: 'ent-1' } } : saved,
		form_choices: choices,
		holdings_preview: holdingsPreview,
		statement_check: noStatement,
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
		screen.getByText("Removes this entry's holdings. The balance stays.")
	).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
	await waitFor(() => expect(balanceFields()).toHaveLength(2));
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
	await pickManual();
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('enter an amount');
	expect(screen.getByLabelText('Value 2')).toHaveAttribute('aria-invalid', 'true');
});

test('a liability has only the balance', async () => {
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
	expect(screen.queryByRole('button', { name: 'Use holdings instead' })).toBeNull();
});

import { pasteApplied, pasteReview } from './testing.ts';

async function fillFromPaste() {
	await fireEvent.input(screen.getByLabelText('Pasted holdings'), { target: { value: '{}' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Convert' }));
	await fireEvent.change(await screen.findByLabelText('Class for line 2'), {
		target: { value: 'cls-cash' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Accept' }));
}

test('JSON input replaces only the holding rows and opens the form, saving nothing', async () => {
	const { calls, onSaved } = holdingsSetup(holdingsEntry, {
		holdings_paste_prompt: 'P',
		read_pasted_holdings: pasteReview,
		apply_pasted_holdings: pasteApplied
	});
	await fireEvent.click(await screen.findByRole('button', { name: 'JSON input' }));
	expect(screen.getByRole('button', { name: 'Copy the prompt' })).toBeInTheDocument();
	await fillFromPaste();
	await waitFor(() => expect(screen.getAllByLabelText(/^Value \d/)).toHaveLength(2));
	expect((screen.getByLabelText('Value 1') as HTMLInputElement).value).toBe('5000');
	expect(screen.getByLabelText('Security 2')).toHaveValue('sec-new');
	expect(screen.getByLabelText('Ownership %')).toHaveValue('100');
	expect(onSaved).not.toHaveBeenCalled();
	expect(calls.some((c) => c.cmd === 'save_entry')).toBe(false);
	await waitFor(() => {
		const asked = calls.filter((c) => c.cmd === 'holdings_preview');
		expect((asked.at(-1)!.args.holdings as unknown[]).length).toBe(2);
	});
});

test('editing a saved entry opens the form directly, with Paste holdings above', async () => {
	fakeCore({
		entry_form: { ...holdingsEntry, input: { ...holdingsEntry.input, id: 'ent-1' } },
		form_choices: choices,
		holdings_preview: holdingsPreview,
		statement_check: noStatement
	});
	render(EntryForm, {
		accountId: 'acc-broker',
		entryId: 'ent-1',
		onSaved: vi.fn(),
		onCancel: vi.fn()
	});
	await screen.findByRole('form', { name: 'Edit entry' });
	expect(screen.getByRole('button', { name: 'Paste holdings' })).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Manual input' })).toBeNull();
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
			args.statementTotal === ''
				? noStatement
				: args.statementTotal === '15,000'
					? { ...noStatement, state: 'matches', message: 'Matches the statement' }
					: {
							...noStatement,
							state: 'short',
							difference: { amount: '200', currency: 'CAD', text: '200.00' },
							message: 'Holdings are 200.00 CAD short of the statement'
						}
	});
	await pickManual();
	await fireEvent.input(screen.getByLabelText('Statement total'), {
		target: { value: '15,200' }
	});
	expect(await screen.findByTestId('statement-check')).toHaveTextContent(
		'Holdings are 200.00 CAD short of the statement'
	);
	expect(screen.getByTestId('statement-check')).toHaveClass('red');
	const asked = calls.filter((c) => c.cmd === 'statement_check').at(-1)!.args;
	expect(asked.statementTotal).toBe('15,200');
	expect(asked.accountId).toBe('acc-broker');
	await fireEvent.input(screen.getByLabelText('Statement total'), {
		target: { value: '15,000' }
	});
	await waitFor(() =>
		expect(screen.getByTestId('statement-check')).toHaveTextContent('Matches the statement')
	);
	expect(screen.getByTestId('statement-check')).toHaveClass('green');
	// A short holdings total never stops a save, and the typed total isn't sent.
	await fireEvent.input(screen.getByLabelText('Statement total'), {
		target: { value: '99' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	await vi.waitFor(() => expect(onSaved).toHaveBeenCalledWith('ent-new'));
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as Record<string, unknown>;
	expect(JSON.stringify(saved)).not.toContain('statement');
});

test("a statement total the core can't read shows beside its field", async () => {
	holdingsSetup(holdingsEntry, {
		statement_check: (args: Record<string, unknown>) => {
			if (args.statementTotal === '') return noStatement;
			throw { field: 'statement_total', message: "that isn't a number" };
		}
	});
	await pickManual();
	await fireEvent.input(screen.getByLabelText('Statement total'), {
		target: { value: 'abc' }
	});
	expect(await screen.findByRole('alert')).toHaveTextContent("that isn't a number");
	expect(screen.getByLabelText('Statement total')).toHaveAttribute('aria-invalid', 'true');
});

const todays = { ...holdingsEntry, tracks_holdings: true, input: { ...holdingsEntry.input, id: 'ent-today', notes: 'n' } };

test("changing the date of today's entry, opened by Add entry, makes a new entry", async () => {
	const { calls, onSaved } = setupWith({ entry_form: todays, entry_form_from_update: todays });
	await pickManual();
	await fireEvent.input(screen.getByLabelText('Date'), { target: { value: '2026-11-30' } });
	expect(screen.queryByText(/Saving edits today's entry/)).toBeNull();
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof todays.input;
	expect([saved.id, saved.notes, saved.date]).toEqual(['', '', '2026-11-30']);
});

test("Stop tracking on today's entry reloads that entry", async () => {
	const { calls } = setupWith({
		entry_form: todays,
		entry_form_from_update: todays,
		clear_entry_holdings: null
	});
	await pickManual();
	await fireEvent.click(
		screen.getByRole('button', { name: 'Stop tracking holdings for this entry' })
	);
	await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
	await waitFor(() =>
		expect(calls.filter((c) => c.cmd === 'entry_form').at(-1)!.args.entryId).toBe('ent-today')
	);
});

test("Use holdings instead starts from the latest entry and edits today's", async () => {
	const latest = {
		...newEntry,
		input: { ...newEntry.input, id: 'ent-today', ownership: '50' }
	};
	const { calls, onSaved } = setupWith({ entry_form_from_update: latest });
	await fireEvent.click(await screen.findByRole('button', { name: 'Use holdings instead' }));
	await pickManual();
	expect(screen.getByLabelText('Ownership %')).toHaveValue('50');
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof newEntry.input;
	expect(saved.id).toBe('ent-today');
});

const generalChoices = [
	{ id: 'general:invested:USD', label: 'General Invested (USD)', currency: 'USD', kind: 'general' },
	{ id: 'general:cash:USD', label: 'Cash (USD)', currency: 'USD', kind: 'general' },
	{ id: 'sec-usd', label: 'USD cash', currency: 'USD', kind: 'currency' },
	...newEntry.security_choices
];
const investment = {
	...holdingsEntry,
	holdings_first: true,
	security_choices: generalChoices,
	input: {
		...holdingsEntry.input,
		id: 'ent-today',
		holdings: [
			{ security_id: 'general:cash:USD', value: '100', quantity: '' },
			{ security_id: 'general:invested:USD', value: '900', quantity: '' }
		]
	}
};

test('an investment account types its two totals as general rows, with no one-balance link', async () => {
	const { calls, onSaved } = setupWith({
		entry_form: investment,
		entry_form_from_update: investment
	});
	expect(await screen.findByRole('button', { name: 'JSON input' })).toBeInTheDocument();
	await pickManual();
	expect(screen.getByLabelText('Value 1')).toHaveValue('100');
	expect(screen.getByLabelText('Value 2')).toHaveValue('900');
	expect(screen.queryByLabelText(/^Units/)).toBeNull();
	expect(screen.queryByRole('button', { name: /one balance/ })).toBeNull();
	expect(screen.queryByRole('button', { name: /Stop tracking/ })).toBeNull();
	// The general Cash stands for the currency's cash security.
	const options = within(screen.getByLabelText('Security 2')).getAllByRole('option');
	expect(options.map((o) => o.textContent)).toContain('Cash (USD)');
	expect(options.map((o) => o.textContent)).not.toContain('USD cash');
	await fireEvent.click(screen.getByRole('button', { name: 'Save entry' }));
	await vi.waitFor(() => expect(onSaved).toHaveBeenCalled());
	const saved = calls.find((c) => c.cmd === 'save_entry')!.args.input as typeof investment.input;
	expect(saved.holdings.map((h) => h.security_id)).toEqual([
		'general:cash:USD',
		'general:invested:USD'
	]);
});

function setupWith(extra: Record<string, unknown>) {
	const calls = fakeCore({
		entry_form: newEntry,
		form_choices: choices,
		statement_check: noStatement,
		holdings_preview: holdingsPreview,
		save_entry: 'ent-today',
		...extra
	});
	const onSaved = vi.fn();
	render(EntryForm, { accountId: 'acc-broker', onSaved, onCancel: vi.fn() });
	return { calls, onSaved };
}
