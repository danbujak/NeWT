import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import StartScreen from './StartScreen.svelte';
import { busy } from './busy.svelte.ts';
import { fakeCore } from './testing.ts';
import type { RecentEntry } from './bindings.ts';

afterEach(() => clearMocks());

const recent: RecentEntry[] = [
	{ path: '/data/Family.db', name: 'Family plan', exists: true },
	{ path: '/data/gone/Old.db', name: 'Old', exists: false }
];

const base = {
	recent_databases: recent,
	suggested_database_path: (a: Record<string, unknown>) => `/data/${a.fileName}`
};

test('offers open, new and Load Sample, with the recent list', async () => {
	fakeCore(base);
	render(StartScreen);
	expect(screen.getByText('No database is open')).toBeInTheDocument();
	for (const label of ['Open database…', 'New database…', 'Load Sample…']) {
		expect(screen.getByRole('button', { name: label })).toBeInTheDocument();
	}
	expect(await screen.findByRole('list', { name: 'Recent databases' })).toBeInTheDocument();
	expect(screen.getByText('not found')).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Open Old' })).not.toBeInTheDocument();
});

test('shows why the last database was not opened', () => {
	fakeCore(base);
	render(StartScreen, { notice: "Couldn't open /data/Family.db: gone" });
	expect(screen.getByRole('alert')).toHaveTextContent("Couldn't open /data/Family.db");
});

test('a recent file opens, and a missing one can be removed', async () => {
	const calls = fakeCore({ ...base, open_database_file: null, remove_recent_database: null });
	vi.spyOn(console, 'error').mockImplementation(() => {});
	render(StartScreen);
	await screen.findByRole('list', { name: 'Recent databases' });
	await fireEvent.click(screen.getByRole('button', { name: 'Remove Old from the list' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'remove_recent_database',
			args: { path: '/data/gone/Old.db' }
		})
	);
	await fireEvent.click(screen.getByRole('button', { name: 'Open Family plan' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'open_database_file', args: { path: '/data/Family.db' } })
	);
});

test('Load Sample asks for a file name and sends it', async () => {
	const calls = fakeCore({
		...base,
		'plugin:dialog|save': '/data/Sample.db',
		load_sample_database: null
	});
	vi.spyOn(console, 'error').mockImplementation(() => {});
	render(StartScreen);
	await fireEvent.click(screen.getByRole('button', { name: 'Load Sample…' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'load_sample_database', args: { path: '/data/Sample.db' } })
	);
	expect(calls).toContainEqual({ cmd: 'suggested_database_path', args: { fileName: 'Sample.db' } });
});

test("a refused file shows the core's message", async () => {
	fakeCore({
		...base,
		'plugin:dialog|save': '/data/Family.db',
		new_database_file: () => {
			throw { field: null, message: '/data/Family.db already exists' };
		}
	});
	render(StartScreen);
	await fireEvent.click(screen.getByRole('button', { name: 'New database…' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('already exists');
});

test('opening an old database says it is being updated, until it is done', async () => {
	let finish = () => {};
	fakeCore({
		...base,
		database_opening_message: 'Updating your database. This happens once.',
		open_database_file: () => new Promise<null>((done) => (finish = () => done(null)))
	});
	vi.spyOn(console, 'error').mockImplementation(() => {});
	render(StartScreen);
	await fireEvent.click(await screen.findByRole('button', { name: 'Open Family plan' }));
	await vi.waitFor(() =>
		expect(busy.message).toBe('Updating your database. This happens once.')
	);
	finish();
	await vi.waitFor(() => expect(busy.message).toBeNull());
});
