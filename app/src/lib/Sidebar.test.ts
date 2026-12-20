import { render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import Sidebar from './Sidebar.svelte';
import { fakeCore } from './testing.ts';

afterEach(() => clearMocks());

test('shows the screens, with the unbuilt ones marked coming soon', async () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/accounts/abc' });
	expect(screen.getByRole('link', { name: 'Accounts' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByText(/^Dashboard/)).toHaveAttribute('aria-disabled', 'true');
	expect(screen.getByText(/^Update all/)).toHaveTextContent('Coming soon');
	expect(await screen.findByText('NeWT 9.9.9')).toBeInTheDocument();
});

test('says so when the core does not answer', async () => {
	fakeCore({
		app_version: () => {
			throw new Error('core unavailable');
		}
	});
	render(Sidebar, { path: '/accounts' });
	expect(await screen.findByRole('alert')).toHaveTextContent('Could not reach the core');
});
