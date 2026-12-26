import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import DraftCard from './DraftCard.svelte';
import type { DraftCard as Card, DraftRow } from './bindings.ts';
import { noChoices } from './assistant.svelte.ts';
import { fakeCore } from './testing.ts';

afterEach(() => clearMocks());

const money = (text: string) => ({ amount: text.replaceAll(',', ''), currency: 'CAD', text });

const row = (over: Partial<DraftRow> = {}): DraftRow => ({
	account_id: 'a1',
	account_name: 'Example Savings',
	date: '2026-01-31',
	date_missing: false,
	current: [money('1,000.00')],
	current_date: '2025-12-31',
	drafted: [money('1,500.00')],
	change: money('+500.00'),
	replaces: [],
	holdings: false,
	lines: [],
	removed: [],
	note: '',
	blocked: null,
	...over
});

const card = (rows: DraftRow[], over: Partial<Card> = {}): Card => ({
	id: 7,
	state: 'open',
	rows,
	class_choices: [{ value: 'c1', label: 'Equities' }],
	notes: [],
	...over
});

function show(first: Card, handlers: Record<string, unknown> = {}) {
	const calls = fakeCore(handlers);
	const choices = noChoices();
	const shown = render(DraftCard, {
		card: first,
		choices,
		onchange: (next: Card) => void shown.rerender({ card: next })
	});
	return calls;
}

const ok = () => screen.getByRole('button', { name: 'OK' });

test('OK saves the ticked rows only, then offers Undo', async () => {
	const rows = [row(), row({ account_name: 'Example Chequing', date_missing: true })];
	const calls = show(card(rows), {
		assistant_save_drafts: card(rows, { state: 'saved' }),
		assistant_undo_drafts: card(rows, { state: 'undone' })
	});
	expect(screen.getByText('No date on the statement')).toBeInTheDocument();
	await fireEvent.click(screen.getAllByRole('checkbox')[1]);
	expect(calls).toHaveLength(0);
	await fireEvent.click(ok());
	await waitFor(() => expect(screen.getByRole('button', { name: 'Undo' })).toBeInTheDocument());
	expect(calls[0]).toEqual({
		cmd: 'assistant_save_drafts',
		args: { card: 7, rows: [{ row: 0, lines: [] }] }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
	expect(await screen.findByText('Undone')).toBeInTheDocument();
});

test('a blocked row says why and cannot be ticked, so OK is off', () => {
	show(card([row({ blocked: 'The account was closed by this date.' })]));
	expect(screen.getByRole('checkbox')).toBeDisabled();
	expect(screen.getByRole('checkbox')).not.toBeChecked();
	expect(screen.getByText('The account was closed by this date.')).toBeInTheDocument();
	expect(ok()).toBeDisabled();
});

test('a new security needs a class before OK', async () => {
	const line = {
		position: 1,
		status: 'new',
		label: 'EXA · Example Fund (CAD)',
		candidates: [],
		kind: 'invested',
		symbol: 'EXA',
		exchange: '',
		name: 'Example Fund',
		currency: 'CAD',
		value: money('1,200.00'),
		class_label: '',
		message: '',
		combined: 1
	};
	const rows = [row({ holdings: true, lines: [line], replaces: [money('900.00')] })];
	const calls = show(card(rows), { assistant_save_drafts: card(rows, { state: 'saved' }) });
	expect(screen.getByText('Replaces the entry of this date (900.00 CAD)')).toBeInTheDocument();
	expect(ok()).toBeDisabled();
	await fireEvent.change(screen.getByRole('combobox'), { target: { value: 'c1' } });
	await fireEvent.click(ok());
	await waitFor(() => expect(calls).toHaveLength(1));
	expect(calls[0].args).toEqual({
		card: 7,
		rows: [{ row: 0, lines: [{ position: 1, security_id: '', class_id: 'c1' }] }]
	});
});

test('what was unticked stays unticked when the card is shown again', async () => {
	fakeCore({});
	const choices = noChoices();
	const props = { card: card([row()]), choices, onchange: () => {} };
	const first = render(DraftCard, props);
	await fireEvent.click(screen.getByRole('checkbox'));
	first.unmount();
	render(DraftCard, props);
	expect(screen.getByRole('checkbox')).not.toBeChecked();
});
