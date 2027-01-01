import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import HoldingsEditor from './HoldingsEditorHost.svelte';
import { fakeCore, newEntry, securitiesScreen } from './testing.ts';

afterEach(() => clearMocks());

const choices = newEntry.security_choices;
const rows = () => [
	{ security_id: 'sec-exa', value: '', quantity: '', cost: '' },
	{ security_id: 'sec-cad', value: '', quantity: '', cost: '' }
];

test('adds and removes rows, and the last row cannot be removed', async () => {
	const onchange = vi.fn();
	render(HoldingsEditor, { initial: rows(), choices, onchange });
	expect(screen.getAllByLabelText(/^Security \d/)).toHaveLength(2);
	await fireEvent.click(screen.getByRole('button', { name: '+ Add holding' }));
	expect(screen.getAllByLabelText(/^Security \d/)).toHaveLength(3);
	await fireEvent.click(screen.getByRole('button', { name: 'Remove holding 3' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Remove holding 2' }));
	expect(screen.getAllByLabelText(/^Security \d/)).toHaveLength(1);
	expect(screen.getByRole('button', { name: 'Remove holding 1' })).toBeDisabled();
	expect(onchange).toHaveBeenCalled();
});

test('shows the currency by the value, and no units for cash', async () => {
	render(HoldingsEditor, { initial: rows(), choices });
	expect(screen.getByLabelText('Value 1').closest('label')).toHaveTextContent('USD');
	expect(screen.getByLabelText('Value 2').closest('label')).toHaveTextContent('CAD');
	expect(screen.getByLabelText('Units 1')).toBeInTheDocument();
	expect(screen.queryByLabelText('Units 2')).toBeNull();
});

test('shows the core errors beside the row and field they name', async () => {
	render(HoldingsEditor, {
		initial: rows(),
		choices,
		errors: {
			'holdings.1.value': 'enter an amount',
			'holdings.0.security': 'Choose a security.'
		}
	});
	expect(screen.getByLabelText('Value 2')).toHaveAttribute('aria-invalid', 'true');
	expect(screen.getAllByRole('alert').map((a) => a.textContent)).toEqual([
		'Choose a security.',
		'enter an amount'
	]);
});

test('New security… opens the fields in place, creates it, and selects it', async () => {
	const onsecuritycreated = vi.fn(async () => {});
	const calls = fakeCore({
		securities_screen: securitiesScreen,
		save_security: 'sec-new'
	});
	render(HoldingsEditor, {
		initial: [{ security_id: '', value: '', quantity: '', cost: '' }],
		choices: [
			...choices,
			{
				id: 'sec-new',
				label: 'EXB · Example B (CAD)',
				currency: 'CAD',
				kind: 'invested'
			}
		],
		onsecuritycreated
	});
	await fireEvent.change(screen.getByLabelText('Security 1'), {
		target: { value: '__new__' }
	});
	const form = await screen.findByRole('form', { name: 'New security' });
	await waitFor(() =>
		expect(within(form).getByRole('option', { name: 'Equities / US equity' })).toBeInTheDocument()
	);
	await fireEvent.input(within(form).getByLabelText('Name'), {
		target: { value: 'Example B' }
	});
	await fireEvent.input(within(form).getByLabelText('Currency'), {
		target: { value: 'CAD' }
	});
	await fireEvent.change(within(form).getByLabelText('Class'), {
		target: { value: 'cl-us' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Add security' }));
	await waitFor(() => expect(screen.queryByRole('form', { name: 'New security' })).toBeNull());
	expect(onsecuritycreated).toHaveBeenCalled();
	expect(calls.find((c) => c.cmd === 'save_security')!.args.input).toMatchObject({
		id: '',
		kind: 'invested',
		name: 'Example B',
		currency: 'CAD',
		class_id: 'cl-us'
	});
	expect(screen.getByLabelText('Security 1')).toHaveValue('sec-new');
});

test('works out the third box from the other two', async () => {
	const calls = fakeCore({ solve_holding: { field: 'total', value: '100' } });
	render(HoldingsEditor, {
		initial: [{ security_id: 'sec-exa', value: '', quantity: '4', cost: '' }],
		choices
	});
	await fireEvent.input(screen.getByLabelText('Price per unit 1'), { target: { value: '25' } });
	await waitFor(() => expect(screen.getByLabelText('Value 1')).toHaveValue('100'));
	expect(calls.filter((c) => c.cmd === 'solve_holding').at(-1)!.args).toMatchObject({
		edited: 'price',
		units: '4',
		price: '25'
	});
});

test('cash has only a total', () => {
	render(HoldingsEditor, { initial: rows(), choices });
	expect(screen.getByLabelText('Price per unit 1')).toBeInTheDocument();
	expect(screen.queryByLabelText('Price per unit 2')).toBeNull();
});

test('a worked-out price goes when the units are cleared', async () => {
	const calls = fakeCore({ solve_holding: { field: 'price', value: '25' } });
	render(HoldingsEditor, {
		initial: [{ security_id: 'sec-exa', value: '100', quantity: '4', cost: '' }],
		choices
	});
	const price = screen.getByLabelText('Price per unit 1');
	await waitFor(() => expect(price).toHaveValue('25'));
	// Loading works out the price and leaves the total as it was.
	expect(screen.getByLabelText('Value 1')).toHaveValue('100');
	const units = screen.getByLabelText('Units 1');
	await fireEvent.input(units, { target: { value: '' } });
	await fireEvent.blur(units);
	await waitFor(() => expect(price).toHaveValue(''));
	await fireEvent.input(screen.getByLabelText('Value 1'), { target: { value: '200' } });
	expect(calls.filter((c) => c.cmd === 'solve_holding').at(-1)!.args).toMatchObject({
		price: '',
		units: ''
	});
});

test('has a cost box for securities and none for cash', () => {
	render(HoldingsEditor, { initial: rows(), choices });
	expect(screen.getByLabelText('Cost 1')).toBeInTheDocument();
	expect(screen.queryByLabelText('Cost 2')).toBeNull();
});
