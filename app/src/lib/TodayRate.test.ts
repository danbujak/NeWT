import { render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import TodayRate, { forgetAsked } from './TodayRate.svelte';
import { fakeCore } from './testing.ts';

afterEach(() => {
	clearMocks();
	forgetAsked();
});

const rate = (day: string, current: boolean) => ({
	rate: '1.3750',
	day,
	source: 'Bank of Canada',
	current
});

test('shows today’s rate without asking the Bank', async () => {
	const calls = fakeCore({ today_rate: rate('Dec 18', true) });
	render(TodayRate, { place: '/dashboard', database: 'a' });
	expect(await screen.findByText(/1 USD = 1.3750 CAD/)).toBeInTheDocument();
	expect(screen.getByText('Bank of Canada, Dec 18')).toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'fetch_today_rate')).toBe(false);
});

test('fetches a newer rate when the stored one is old', async () => {
	let fetched = false;
	fakeCore({
		today_rate: () => (fetched ? rate('Dec 18', false) : rate('Dec 1', false)),
		fetch_today_rate: () => (fetched = true)
	});
	render(TodayRate, { place: '/dashboard', database: 'a' });
	await waitFor(() => expect(screen.getByText('Bank of Canada, Dec 18')).toBeInTheDocument());
});

test('keeps the stored rate when the Bank can’t be reached', async () => {
	const calls = fakeCore({
		today_rate: rate('Dec 1', false),
		fetch_today_rate: () => {
			throw new Error('offline');
		}
	});
	const { rerender } = render(TodayRate, { place: '/dashboard', database: 'a' });
	await waitFor(() => expect(calls.some((c) => c.cmd === 'fetch_today_rate')).toBe(true));
	await rerender({ place: '/accounts', database: 'a' });
	expect(screen.getByText('Bank of Canada, Dec 1')).toBeInTheDocument();
	expect(calls.filter((c) => c.cmd === 'fetch_today_rate')).toHaveLength(1);
});
