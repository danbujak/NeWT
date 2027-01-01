import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Sidebar from './Sidebar.svelte';
import { helpTopics } from './help.ts';
import { fakeCore, snapshotCheck } from './testing.ts';
import { updateMode, startUpdate, endUpdate } from './updateMode.svelte.ts';

afterEach(() => clearMocks());

test('shows the screens, highlighting the current one', async () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/accounts/abc' });
	expect(screen.getByRole('link', { name: 'Accounts' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Dashboard' })).toHaveAttribute('href', '/dashboard');
	expect(screen.getByRole('link', { name: 'Dashboard' })).not.toHaveAttribute('aria-current');
	expect(screen.queryByRole('link', { name: 'Update all' })).not.toBeInTheDocument();
});

test('highlights Dashboard on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/dashboard' });
	expect(screen.getByRole('link', { name: 'Dashboard' })).toHaveAttribute('aria-current', 'page');
});

test('has an Allocation link right after Accounts, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/allocation' });
	const links = screen.getAllByRole('link').map((a) => a.textContent);
	expect(links.indexOf('Allocation')).toBe(links.indexOf('Accounts') + 1);
	expect(links.indexOf('Plan')).toBe(links.indexOf('Allocation') + 1);
	expect(links.indexOf('Targets')).toBe(links.indexOf('Plan') + 1);
	expect(links.indexOf('Charts')).toBe(links.indexOf('Targets') + 1);
	expect(links.indexOf('Retirement')).toBe(links.indexOf('Charts') + 1);
	expect(links.indexOf('Income')).toBe(links.indexOf('Retirement') + 1);
	expect(links.indexOf('Snapshots')).toBe(links.indexOf('Income') + 1);
	expect(screen.getByRole('link', { name: 'Allocation' })).toHaveAttribute('href', '/allocation');
	expect(screen.getByRole('link', { name: 'Allocation' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Accounts' })).not.toHaveAttribute('aria-current');
});

test('has a Snapshots link, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/snapshots' });
	expect(screen.getByRole('link', { name: 'Snapshots' })).toHaveAttribute('href', '/snapshots');
	expect(screen.getByRole('link', { name: 'Snapshots' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Accounts' })).not.toHaveAttribute('aria-current');
});

test('has a Targets link, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/targets' });
	expect(screen.getByRole('link', { name: 'Targets' })).toHaveAttribute('href', '/targets');
	expect(screen.getByRole('link', { name: 'Targets' })).toHaveAttribute('aria-current', 'page');
});

test('has Settings at the bottom, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/settings' });
	expect(screen.getByRole('link', { name: 'Settings' })).toHaveAttribute('href', '/settings');
	expect(screen.getByRole('link', { name: 'Settings' })).toHaveAttribute('aria-current', 'page');
	expect(screen.getByRole('link', { name: 'Accounts' })).not.toHaveAttribute('aria-current');
});

test('shows the open database name, and none when nothing is open', async () => {
	const { database } = await import('./databaseInfo.svelte.ts');
	fakeCore({ app_version: '9.9.9' });
	database.info = { open: true, path: '/data/Family.db', name: 'Family plan', notice: null };
	const { unmount } = render(Sidebar, { path: '/dashboard' });
	expect(screen.getByLabelText('Open database')).toHaveTextContent('Family plan');
	unmount();
	database.info = null;
	render(Sidebar, { path: '/dashboard' });
	expect(screen.queryByLabelText('Open database')).not.toBeInTheDocument();
});

test('the Close database link closes it, and shows the core message when it fails', async () => {
	const { database } = await import('./databaseInfo.svelte.ts');
	database.info = { open: true, path: '/data/Family.db', name: 'Family plan', notice: null };
	const calls = fakeCore({
		app_version: '9.9.9',
		close_database: () => {
			throw { field: null, message: 'the database is busy' };
		}
	});
	render(Sidebar, { path: '/dashboard' });
	await fireEvent.click(screen.getByRole('button', { name: 'Close database' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('the database is busy');
	expect(calls).toContainEqual({ cmd: 'close_database', args: {} });
	database.info = null;
});

test('has a History link after Snapshots, highlighted on its screen', () => {
	fakeCore({ app_version: '9.9.9' });
	render(Sidebar, { path: '/history' });
	const links = screen.getAllByRole('link').map((a) => a.textContent);
	expect(links.indexOf('History')).toBe(links.indexOf('Snapshots') + 1);
	expect(screen.getByRole('link', { name: 'History' })).toHaveAttribute('aria-current', 'page');
});

test('has Record snapshot just above Settings, and it skips amounts typed but not accepted', async () => {
	const calls = fakeCore({ app_version: '9.9.9', snapshot_check: snapshotCheck() });
	startUpdate();
	updateMode.typed['acc-1'] = { value: '5', base: '4', name: 'Example' };
	updateMode.typed['acc-2'] = { value: '4', base: '4', name: 'Example' };
	render(Sidebar, { path: '/history' });
	const button = screen.getByRole('button', { name: 'Record snapshot' });
	const settings = screen.getByRole('link', { name: 'Settings' });
	expect(button.closest('.snapshot')?.nextElementSibling).toBe(settings.closest('.foot'));
	await fireEvent.click(button);
	await screen.findByRole('group', { name: 'Record snapshot' });
	expect(calls.find((c) => c.cmd === 'snapshot_check')?.args.skip).toEqual(['acc-1']);
	// Escape works wherever the focus is.
	await fireEvent.keyDown(document.body, { key: 'Escape' });
	expect(screen.queryByRole('group', { name: 'Record snapshot' })).toBeNull();
	endUpdate();
});

test('Quit asks before closing, even with nothing typed', async () => {
	const calls = fakeCore({ app_version: '9.9.9', quit_app: () => null });
	render(Sidebar, { path: '/dashboard' });
	await fireEvent.click(screen.getByRole('button', { name: 'Quit' }));
	const ask = screen.getByRole('group', { name: 'Quit NeWT' });
	expect(ask).toHaveTextContent('Quit NeWT?');
	expect(calls.filter((c) => c.cmd === 'quit_app')).toHaveLength(0);
	await fireEvent.click(within(ask).getByRole('button', { name: 'Quit' }));
	expect(calls).toContainEqual({ cmd: 'quit_app', args: {} });
});

test('Quit warns when something typed would be lost', async () => {
	const { currencyHold } = await import('./currencyHold.svelte.ts');
	const calls = fakeCore({ app_version: '9.9.9', quit_app: () => null });
	const quits = () => calls.filter((c) => c.cmd === 'quit_app').length;
	startUpdate();
	updateMode.typed['acc-1'] = { value: '5', base: '4', name: 'Example' };
	render(Sidebar, { path: '/accounts' });
	await fireEvent.click(screen.getByRole('button', { name: 'Quit' }));
	expect(screen.getByRole('group', { name: 'Quit NeWT' })).toHaveTextContent(
		'Unsaved changes will be lost.'
	);
	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(quits()).toBe(0);
	endUpdate();

	// An edit on Goals or Retirement holds the currency switch, and counts too.
	currencyHold.count = 1;
	await fireEvent.click(screen.getByRole('button', { name: 'Quit' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Quit anyway' }));
	expect(quits()).toBe(1);
	currencyHold.count = 0;
});

test('the quit question drops the warning once nothing is unsaved', async () => {
	const { unsavedHold } = await import('./unsaved.svelte.ts');
	fakeCore({ app_version: '9.9.9' });
	unsavedHold.count = 1;
	render(Sidebar, { path: '/settings/lists' });
	await fireEvent.click(screen.getByRole('button', { name: 'Quit' }));
	const ask = screen.getByRole('group', { name: 'Quit NeWT' });
	expect(ask).toHaveTextContent('Unsaved changes will be lost.');
	unsavedHold.count = 0;
	await vi.waitFor(() => expect(ask).toHaveTextContent('Quit NeWT?'));
});

test('every screen in the sidebar has a help topic, in the same order', () => {
	fakeCore({ app_version: '9.9.9' });
	const { container } = render(Sidebar, { path: '/dashboard' });
	const screens = [...container.querySelectorAll('a.item, a.gear')].map((a) =>
		a.getAttribute('href')?.slice(1)
	);
	expect(helpTopics.map((t) => t.id)).toEqual(['overview', ...screens]);
});
