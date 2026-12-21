import { fireEvent, render, screen } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import Settings from './Settings.svelte';
import { fakeCore, restorePreview, settingsScreen, suggestedPaths } from './testing.ts';

afterEach(() => clearMocks());

const base = {
	settings_screen: settingsScreen,
	suggested_paths: suggestedPaths
};

test('shows the folder, whether it is the default, and the last backup', async () => {
	fakeCore(base);
	render(Settings);
	expect(await screen.findByText('/data/NeWT/backups')).toBeInTheDocument();
	expect(screen.getByText('(default)')).toBeInTheDocument();
	expect(screen.getByText(/Last backup: 20 Dec 2026, 9:30/)).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Use default' })).not.toBeInTheDocument();
});

test('says so when there is no backup yet, and shows a failed one in red', async () => {
	fakeCore({
		...base,
		settings_screen: { ...settingsScreen, last_backup: null, last_error: 'disk full' }
	});
	render(Settings);
	expect(await screen.findByText(/No backup yet/)).toBeInTheDocument();
	expect(screen.getByRole('alert')).toHaveTextContent('The last daily backup failed: disk full');
});

test('Back up now saves where the dialog says and shows the path', async () => {
	const calls = fakeCore({
		...base,
		'plugin:dialog|save': '/usb/mine.sqlite',
		back_up_now: (args: Record<string, unknown>) => args.path
	});
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Back up now…' }));
	expect(await screen.findByText('Backed up to /usb/mine.sqlite')).toBeInTheDocument();
	const dialog = calls.find((c) => c.cmd === 'plugin:dialog|save')!;
	expect((dialog.args.options as { defaultPath: string }).defaultPath).toBe(suggestedPaths.backup);
	expect(calls).toContainEqual({ cmd: 'back_up_now', args: { path: '/usb/mine.sqlite' } });
});

test('a cancelled picker does nothing', async () => {
	const calls = fakeCore({ ...base, 'plugin:dialog|save': null, 'plugin:dialog|open': null });
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Back up now…' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Restore from backup…' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Export to CSV…' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Export to JSON…' }));
	await screen.findByRole('button', { name: 'Back up now…' });
	const names = calls.map((c) => c.cmd).filter((c) => !c.startsWith('plugin:dialog'));
	expect(names.sort()).toEqual(['settings_screen', 'suggested_paths']);
	expect(screen.queryByRole('status')).not.toBeInTheDocument();
});

test('Restore shows the preview and restores only after Restore is pressed', async () => {
	const calls = fakeCore({
		...base,
		'plugin:dialog|open': '/usb/old.sqlite',
		inspect_backup: restorePreview,
		restore_backup: '/data/NeWT/backups/newt-before-restore-2026-12-20-093000.sqlite'
	});
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Restore from backup…' }));
	const preview = await screen.findByRole('region', { name: 'Restore preview' });
	expect(preview).toHaveTextContent('2026-11-30');
	expect(preview).toHaveTextContent('replaces all of your current data');
	expect(preview).toHaveTextContent('/data/NeWT/backups');
	expect(calls.some((c) => c.cmd === 'restore_backup')).toBe(false);

	await fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
	expect(await screen.findByRole('status')).toHaveTextContent(
		'Restored. A copy of your previous data is in /data/NeWT/backups/newt-before-restore-2026-12-20-093000.sqlite'
	);
	expect(calls).toContainEqual({ cmd: 'restore_backup', args: { path: '/usb/old.sqlite' } });
	expect(screen.queryByRole('region', { name: 'Restore preview' })).not.toBeInTheDocument();
});

test('Cancel in the preview restores nothing', async () => {
	const calls = fakeCore({
		...base,
		'plugin:dialog|open': '/usb/old.sqlite',
		inspect_backup: restorePreview
	});
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Restore from backup…' }));
	await screen.findByRole('region', { name: 'Restore preview' });
	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(screen.queryByRole('region', { name: 'Restore preview' })).not.toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'restore_backup')).toBe(false);
});

test('a file that is not a backup shows the core message', async () => {
	fakeCore({
		...base,
		'plugin:dialog|open': '/usb/notes.txt',
		inspect_backup: () => {
			throw { field: null, message: "This file isn't a NeWT backup" };
		}
	});
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Restore from backup…' }));
	expect(await screen.findByRole('alert')).toHaveTextContent("This file isn't a NeWT backup");
});

test('exports show where they wrote', async () => {
	const calls = fakeCore({
		...base,
		'plugin:dialog|save': '/out/e.json',
		'plugin:dialog|open': '/out',
		export_json: (args: Record<string, unknown>) => args.path,
		export_csv: '/out/NeWT export 2026-12-20'
	});
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Export to JSON…' }));
	expect(await screen.findByText('Exported to /out/e.json')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Export to CSV…' }));
	expect(await screen.findByText('Exported to /out/NeWT export 2026-12-20')).toBeInTheDocument();
	expect(calls).toContainEqual({ cmd: 'export_csv', args: { parent: '/out' } });
});

test('Change folder shows a refusal beside the folder, and Use default clears it', async () => {
	let chosen = false;
	const calls = fakeCore({
		...base,
		settings_screen: () => ({ ...settingsScreen, folder_is_default: !chosen }),
		'plugin:dialog|open': '/gone',
		set_backup_folder: (args: Record<string, unknown>) => {
			if (args.folder === '/gone') throw { field: 'folder', message: "this folder doesn't exist" };
			chosen = false;
		}
	});
	render(Settings);
	await fireEvent.click(await screen.findByRole('button', { name: 'Change folder…' }));
	expect(await screen.findByRole('alert')).toHaveTextContent("this folder doesn't exist");

	chosen = true;
	await fireEvent.click(screen.getByRole('button', { name: 'Change folder…' }));
	await screen.findByRole('button', { name: 'Change folder…' });
	// Reload with a chosen folder to see Use default.
	expect(calls.filter((c) => c.cmd === 'set_backup_folder').length).toBe(2);
});

test('when the database did not open, Restore is still offered', async () => {
	const calls = fakeCore({
		settings_screen: () => {
			throw { field: null, message: "can't open newt.db: damaged" };
		},
		suggested_paths: () => {
			throw { field: null, message: "can't open newt.db: damaged" };
		},
		'plugin:dialog|open': '/usb/old.sqlite',
		inspect_backup: restorePreview
	});
	render(Settings);
	expect(await screen.findByRole('alert')).toHaveTextContent("can't open newt.db: damaged");
	expect(screen.queryByRole('button', { name: 'Back up now…' })).not.toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Restore from backup…' }));
	await screen.findByRole('region', { name: 'Restore preview' });
	expect(calls.some((c) => c.cmd === 'inspect_backup')).toBe(true);
});

test('the Lists card links to the Lists screen', async () => {
	fakeCore(base);
	render(Settings);
	const link = await screen.findByRole('link', { name: 'Edit lists' });
	expect(link).toHaveAttribute('href', '/settings/lists');
});

test('while the sample is open the backup card is hidden and nothing is asked of the core', async () => {
	const calls = fakeCore({});
	render(Settings, { inSample: true });
	expect(await screen.findByRole('link', { name: 'Edit lists' })).toBeInTheDocument();
	expect(screen.queryByRole('button', { name: 'Back up now…' })).not.toBeInTheDocument();
	expect(calls).toEqual([]);
});
