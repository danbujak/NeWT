import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Databases from './Databases.svelte';
import { fakeCore } from './testing.ts';
import type { DatabaseInfo } from './bindings.ts';

afterEach(() => clearMocks());

const own: DatabaseInfo = {
	path: '/data/NeWT/newt.db',
	name: 'newt.db',
	kind: 'own',
	sample_path: '/data/NeWT/sample/newt-sample.db',
	notice: null
};

test('own data: offers open, new and the sample, but no way back or reset', () => {
	render(Databases, { info: own });
	expect(screen.getByText('Your own data')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Open database…' })).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'New database…' })).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Open the sample data' })).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Back to my data' })).not.toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Reset the sample data' })).not.toBeInTheDocument();
});

test('the sample: offers reset and the way back', () => {
	render(Databases, { info: { ...own, kind: 'sample' } });
	expect(screen.getByRole('button', { name: 'Reset the sample data' })).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Back to my data' })).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Open the sample data' })).not.toBeInTheDocument();
});

test('Open database sends the picked path, then starts over', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({
		'plugin:dialog|open': '/docs/Family.db',
		open_database_file: null
	});
	render(Databases, { info: own, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Open database…' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalled());
	expect(calls).toContainEqual({
		cmd: 'open_database_file',
		args: { path: '/docs/Family.db' }
	});
});

test('New database sends the chosen name', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({
		'plugin:dialog|save': '/docs/New.db',
		new_database_file: null
	});
	render(Databases, { info: own, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'New database…' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalled());
	expect(calls).toContainEqual({
		cmd: 'new_database_file',
		args: { path: '/docs/New.db' }
	});
});

test('a cancelled dialog does nothing', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({
		'plugin:dialog|open': null,
		'plugin:dialog|save': null
	});
	render(Databases, { info: own, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Open database…' }));
	await fireEvent.click(screen.getByRole('button', { name: 'New database…' }));
	await vi.waitFor(() => expect(calls.length).toBe(2));
	expect(onSwitched).not.toHaveBeenCalled();
	expect(calls.map((c) => c.cmd).filter((c) => !c.startsWith('plugin:'))).toEqual([]);
});

test("a refused file shows the core's message and nothing switches", async () => {
	const onSwitched = vi.fn();
	fakeCore({
		'plugin:dialog|open': '/docs/notes.txt',
		open_database_file: () => {
			throw { field: null, message: "/docs/notes.txt isn't a NeWT database" };
		}
	});
	render(Databases, { info: own, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Open database…' }));
	expect(await screen.findByRole('alert')).toHaveTextContent("isn't a NeWT database");
	expect(onSwitched).not.toHaveBeenCalled();
});

test('the sample and reset buttons call their commands', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({
		open_sample_database: null,
		reset_sample_database: null
	});
	const { unmount } = render(Databases, { info: own, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Open the sample data' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalledTimes(1));
	unmount();
	render(Databases, { info: { ...own, kind: 'sample' }, onSwitched });
	await fireEvent.click(screen.getByRole('button', { name: 'Reset the sample data' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalledTimes(2));
	expect(calls.map((c) => c.cmd)).toEqual(['open_sample_database', 'reset_sample_database']);
});

test('shows why the remembered file was not opened', () => {
	render(Databases, { info: { ...own, notice: "Couldn't open /x.db: gone." } });
	expect(screen.getByRole('alert')).toHaveTextContent("Couldn't open /x.db");
});
