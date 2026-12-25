import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import AssessedCard from './AssessedCard.svelte';
import { fakeCore } from './testing.ts';

// Spec 038. All figures are made up.

afterEach(() => clearMocks());

const money = (text: string) => ({ amount: text.replaceAll(',', ''), currency: 'CAD', text });

const card = {
	books: money('600,000.00'),
	loan: money('200,000.00'),
	equity: money('400,000.00'),
	assessed: money('750,000.00'),
	assessed_on: '2026-07-01',
	compared: { percent: '80', against_target: '10 points under target' },
	target: '90',
	history: [{ id: 'as-1', date: '2026-07-01', value: money('750,000.00') }],
	all: null
};

const props = (over = {}) => ({
	accountId: 'acc-house',
	card: { ...card, ...over },
	currency: 'CAD',
	today: '2026-12-20',
	onChanged: async () => {}
});

test('shows the books beside the assessed value', () => {
	render(AssessedCard, props());
	const region = screen.getByRole('region', { name: 'Assessed value' });
	expect(region).toHaveTextContent('600,000.00 CAD');
	expect(region).toHaveTextContent('750,000.00 CAD as of 2026-07-01');
	expect(region).toHaveTextContent('80%');
	expect(region).toHaveTextContent('10 points under target');
	expect(screen.queryByText('All properties, your share')).toBeNull();
});

test('saves what is typed, dated today unless changed', async () => {
	const calls = fakeCore({ save_assessment: null });
	render(AssessedCard, props());
	await fireEvent.click(screen.getByRole('button', { name: 'Update' }));
	await fireEvent.input(screen.getByLabelText(/Assessed value, whole property/), {
		target: { value: '760,000' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(calls).toContainEqual({
		cmd: 'save_assessment',
		args: { accountId: 'acc-house', date: '2026-12-20', value: '760,000' }
	});
});

test('sets the target', async () => {
	const calls = fakeCore({ set_assessed_target: null });
	render(AssessedCard, props());
	await fireEvent.click(screen.getByRole('button', { name: 'Set target (90%)' }));
	await fireEvent.input(screen.getByLabelText(/Books as % of assessed/), {
		target: { value: '95' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(calls).toContainEqual({ cmd: 'set_assessed_target', args: { percent: '95' } });
});

test('deleting a value asks first', async () => {
	const calls = fakeCore({ delete_assessment: null });
	render(AssessedCard, props());
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	expect(calls).toHaveLength(0);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	expect(calls).toContainEqual({ cmd: 'delete_assessment', args: { id: 'as-1' } });
});
