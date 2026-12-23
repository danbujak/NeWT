import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import { flushSync } from 'svelte';
import { currencyHold } from './currencyHold.svelte.ts';
import CurrencySwitch from './CurrencySwitch.svelte';
import { fakeCore } from './testing.ts';

afterEach(() => {
	clearMocks();
	currencyHold.count = 0;
});

const pressed = (name: string) => screen.getByRole('button', { name }).getAttribute('aria-pressed');

test('shows the saved currency and saves a pick', async () => {
	const calls = fakeCore({ dashboard_currency: 'CAD', set_dashboard_currency: null });
	render(CurrencySwitch, { place: '/goals' });
	await waitFor(() => expect(pressed('CAD')).toBe('true'));
	await fireEvent.click(screen.getByRole('button', { name: 'USD' }));
	await waitFor(() => expect(pressed('USD')).toBe('true'));
	expect(calls.find((c) => c.cmd === 'set_dashboard_currency')?.args).toEqual({ currency: 'USD' });
});

test('is held while a form with typed amounts is open', async () => {
	fakeCore({ dashboard_currency: 'CAD' });
	render(CurrencySwitch, { place: '/goals' });
	currencyHold.count = 1;
	flushSync();
	expect(screen.getByRole('button', { name: 'USD' })).toBeDisabled();
	expect(screen.getByRole('group', { name: 'Display currency' })).toHaveAttribute(
		'title',
		'Finish editing first'
	);
});
