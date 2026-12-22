import { render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import Sidebar from './Sidebar.svelte';
import { fakeCore } from './testing.ts';

afterEach(() => clearMocks());

test('shows the screens, highlighting the current one', async () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/accounts/abc' });
	expect(screen.getByRole('link', { name: 'Accounts' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Dashboard' })).toHaveAttribute('href', '/dashboard');
	expect(screen.getByRole('link', { name: 'Dashboard' })).not.toHaveAttribute('aria-current');
	expect(screen.getByRole('link', { name: 'Update all' })).toHaveAttribute('href', '/update-all');
	expect(screen.getByRole('link', { name: 'Update all' })).not.toHaveAttribute('aria-current');
	expect(await screen.findByText('NeWT 9.9.9')).toBeInTheDocument();
});

test('highlights Dashboard on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/dashboard' });
	expect(screen.getByRole('link', { name: 'Dashboard' })).toHaveAttribute('aria-current', 'page');
});

test('has an Allocation link between Accounts and Update all, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/allocation' });
	const links = screen.getAllByRole('link').map((a) => a.textContent);
	expect(links.indexOf('Allocation')).toBe(links.indexOf('Accounts') + 1);
	expect(links.indexOf('Update all')).toBe(links.indexOf('Allocation') + 1);
	expect(screen.getByRole('link', { name: 'Allocation' })).toHaveAttribute('href', '/allocation');
	expect(screen.getByRole('link', { name: 'Allocation' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Accounts' })).not.toHaveAttribute('aria-current');
});

test('highlights Update all on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/update-all' });
	expect(screen.getByRole('link', { name: 'Update all' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Accounts' })).not.toHaveAttribute('aria-current');
});

test('has a Snapshots link, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/snapshots' });
	expect(screen.getByRole('link', { name: 'Snapshots' })).toHaveAttribute('href', '/snapshots');
	expect(screen.getByRole('link', { name: 'Snapshots' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Update all' })).not.toHaveAttribute('aria-current');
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

test('has Settings at the bottom, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/settings' });
	expect(screen.getByRole('link', { name: 'Settings' })).toHaveAttribute('href', '/settings');
	expect(screen.getByRole('link', { name: 'Settings' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Accounts' })).not.toHaveAttribute('aria-current');
});
