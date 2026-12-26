import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import Why from './Why.svelte';
import { fakeCore, whyScreen } from './testing.ts';

afterEach(() => clearMocks());

test('lists each cause with its accounts, and marks estimates', async () => {
	const calls = fakeCore({ why_screen: whyScreen });
	render(Why);
	const market = await screen.findByRole('listitem', { name: 'Market prices' });
	expect(market).toHaveTextContent('estimate');
	expect(market).toHaveTextContent('-900.00');
	expect(within(market).getByRole('link', { name: 'Brokerage' })).toHaveAttribute(
		'href',
		'/accounts/broker'
	);
	expect(screen.getByRole('listitem', { name: 'Money in and out' })).toHaveTextContent('+1,500.00');
	await fireEvent.change(screen.getByLabelText('From'), { target: { value: '2026-06-30' } });
	expect(calls).toContainEqual({
		cmd: 'why_screen',
		args: { from: '2026-06-30', to: null, displayCurrency: 'CAD' }
	});
});

test('says why nothing is shown', async () => {
	fakeCore({
		why_screen: {
			...whyScreen,
			from: null,
			from_choices: [],
			start: null,
			end: null,
			change: null,
			causes: [],
			note: 'No earlier snapshot to compare with.'
		}
	});
	render(Why);
	expect(await screen.findByText('No earlier snapshot to compare with.')).toBeInTheDocument();
});
