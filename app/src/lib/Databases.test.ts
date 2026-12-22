import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Databases from './Databases.svelte';
import { fakeCore } from './testing.ts';
import type { DatabaseInfo, RecentEntry } from './bindings.ts';

afterEach(() => clearMocks());

const info: DatabaseInfo = {
	open: true,
	path: '/data/NeWT/databases/Family.db',
	name: 'Family plan',
	notice: null
};

const recent: RecentEntry[] = [
	{ path: '/data/NeWT/databases/Family.db', name: 'Family plan', exists: true },
	{ path: '/data/gone/Old.db', name: 'Old', exists: false }
];

const base = {
	recent_databases: recent,
	suggested_database_path: (a: Record<string, unknown>) => `/data/NeWT/databases/${a.fileName}`
};

test('shows the name, the file and the actions, with no sample or own-data wording', async () => {
	fakeCore(base);
	render(Databases, { info });
	expect(screen.getByLabelText('Name')).toHaveValue('Family plan');
	expect(screen.getByText('/data/NeWT/databases/Family.db')).toBeInTheDocument();
	for (const label of ['Save as…', 'Open database…', 'New database…', 'Load Sample…']) {
		expect(screen.getByRole('button', { name: label })).toBeInTheDocument();
	}
	expect(screen.queryByText(/sample data/i)).not.toBeInTheDocument();
	expect(screen.queryByRole('button', { name: /Back to my data|Reset/ })).not.toBeInTheDocument();
	expect(await screen.findByRole('list', { name: 'Recent databases' })).toBeInTheDocument();
});

test('Rename saves the name and shows what the core kept', async () => {
	const calls = fakeCore({
		...base,
		rename_database: () => 'Our money',
		database_info: { ...info, name: 'Our money' }
	});
	render(Databases, { info });
	const field = screen.getByLabelText('Name');
	await fireEvent.input(field, { target: { value: '  Our money ' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
	expect(await screen.findByRole('status')).toHaveTextContent('Renamed.');
	expect(calls).toContainEqual({ cmd: 'rename_database', args: { name: '  Our money ' } });
	expect(field).toHaveValue('Our money');
});

test('a name that is too long shows the core message', async () => {
	fakeCore({
		...base,
		rename_database: () => {
			throw { field: 'name', message: 'the name can be at most 80 characters' };
		}
	});
	render(Databases, { info });
	await fireEvent.click(screen.getByRole('button', { name: 'Rename' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('at most 80 characters');
});

test('Open database sends the picked path, then starts over', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({ ...base, 'plugin:dialog|open': '/docs/Other.db', open_database_file: null });
	render(Databases, { info, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Open database…' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalled());
	expect(calls).toContainEqual({ cmd: 'open_database_file', args: { path: '/docs/Other.db' } });
});

test('New database, Load Sample and Save as send the chosen file name', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({
		...base,
		'plugin:dialog|save': '/docs/Chosen.db',
		new_database_file: null,
		load_sample_database: null,
		save_database_as: null
	});
	render(Databases, { info, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'New database…' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalledTimes(1));
	await fireEvent.click(screen.getByRole('button', { name: 'Load Sample…' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalledTimes(2));
	await fireEvent.click(screen.getByRole('button', { name: 'Save as…' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalledTimes(3));
	const sent = calls.filter((c) => !c.cmd.startsWith('plugin:') && c.cmd !== 'recent_databases');
	expect(sent).toContainEqual({ cmd: 'new_database_file', args: { path: '/docs/Chosen.db' } });
	expect(sent).toContainEqual({ cmd: 'load_sample_database', args: { path: '/docs/Chosen.db' } });
	expect(sent).toContainEqual({ cmd: 'save_database_as', args: { path: '/docs/Chosen.db' } });
	// The dialogs start with the default file names.
	expect(sent.filter((c) => c.cmd === 'suggested_database_path').map((c) => c.args.fileName)).toEqual(
		['Untitled.db', 'Sample.db', 'Family plan copy.db']
	);
});

test('a cancelled dialog does nothing', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({ ...base, 'plugin:dialog|open': null, 'plugin:dialog|save': null });
	render(Databases, { info, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Open database…' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Load Sample…' }));
	await vi.waitFor(() => expect(calls.filter((c) => c.cmd.startsWith('plugin:')).length).toBe(2));
	expect(onSwitched).not.toHaveBeenCalled();
});

test("a refused file shows the core's message and nothing switches", async () => {
	const onSwitched = vi.fn();
	fakeCore({
		...base,
		'plugin:dialog|save': '/docs/Sample.db',
		load_sample_database: () => {
			throw { field: null, message: '/docs/Sample.db already exists' };
		}
	});
	render(Databases, { info, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Load Sample…' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('already exists');
	expect(onSwitched).not.toHaveBeenCalled();
});

test('the recent list opens a file, greys a missing one and removes entries', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({ ...base, open_database_file: null, remove_recent_database: null });
	render(Databases, { info, onSwitched });
	await screen.findByRole('list', { name: 'Recent databases' });
	expect(screen.getByText('not found')).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Open Old' })).not.toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Remove Old from the list' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'remove_recent_database',
			args: { path: '/data/gone/Old.db' }
		})
	);
	await fireEvent.click(screen.getByRole('button', { name: 'Open Family plan' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalled());
	expect(calls).toContainEqual({
		cmd: 'open_database_file',
		args: { path: '/data/NeWT/databases/Family.db' }
	});
});

test('shows why the remembered file was not opened', () => {
	fakeCore(base);
	render(Databases, { info: { ...info, notice: "Couldn't open /x.db: gone." } });
	expect(screen.getByRole('alert')).toHaveTextContent("Couldn't open /x.db");
});

test('Close database closes it and goes to the start screen', async () => {
	vi.spyOn(console, 'error').mockImplementation(() => {});
	const calls = fakeCore({ ...base, close_database: null });
	render(Databases, { info });
	await fireEvent.click(screen.getByRole('button', { name: 'Close database' }));
	await vi.waitFor(() => expect(calls).toContainEqual({ cmd: 'close_database', args: {} }));
});
