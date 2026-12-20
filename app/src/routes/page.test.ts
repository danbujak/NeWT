import { render, screen } from '@testing-library/svelte';
import { mockIPC, clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import Page from './+page.svelte';

afterEach(() => clearMocks());

test('shows the version returned by the core', async () => {
	mockIPC((cmd) => (cmd === 'app_version' ? '9.9.9' : undefined));
	render(Page);
	expect(await screen.findByText('Version 9.9.9')).toBeInTheDocument();
});

test('shows an error when the command fails', async () => {
	mockIPC(() => {
		throw new Error('core unavailable');
	});
	render(Page);
	expect(await screen.findByRole('alert')).toHaveTextContent('core unavailable');
});
