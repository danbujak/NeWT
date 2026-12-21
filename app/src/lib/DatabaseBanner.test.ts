import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import DatabaseBanner from './DatabaseBanner.svelte';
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

test("shows nothing for NeWT's own data", async () => {
	const calls = fakeCore({ database_info: own });
	render(DatabaseBanner);
	await vi.waitFor(() => expect(calls.map((c) => c.cmd)).toContain('database_info'));
	expect(screen.queryByRole('status')).not.toBeInTheDocument();
});

test('says loudly that the sample is open and goes back on the button', async () => {
	const onSwitched = vi.fn();
	const calls = fakeCore({
		database_info: { ...own, kind: 'sample' },
		use_own_database: null
	});
	render(DatabaseBanner, { onSwitched });
	expect(await screen.findByRole('status')).toHaveTextContent(
		'SAMPLE DATA. These are made-up numbers. Your own data is not open.'
	);
	await fireEvent.click(screen.getByRole('button', { name: 'Back to my data' }));
	await vi.waitFor(() => expect(onSwitched).toHaveBeenCalled());
	expect(calls.map((c) => c.cmd)).toContain('use_own_database');
});

test('names another open file', async () => {
	fakeCore({ database_info: { ...own, kind: 'other', name: 'Family.db' } });
	render(DatabaseBanner);
	const banner = await screen.findByRole('status');
	expect(banner).toHaveTextContent('Another database is open: Family.db');
});

test('a failed switch back shows the error and stays', async () => {
	const onSwitched = vi.fn();
	fakeCore({
		database_info: { ...own, kind: 'sample' },
		use_own_database: () => {
			throw { field: null, message: "can't open newt.db" };
		}
	});
	render(DatabaseBanner, { onSwitched });
	await fireEvent.click(await screen.findByRole('button', { name: 'Back to my data' }));
	expect(await screen.findByRole('alert')).toHaveTextContent("can't open newt.db");
	expect(onSwitched).not.toHaveBeenCalled();
});
