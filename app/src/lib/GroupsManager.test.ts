import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import GroupsManager from './GroupsManager.svelte';
import { fakeCore, groups } from './testing.ts';

afterEach(() => clearMocks());

test('lists groups with how many accounts are in each', async () => {
	fakeCore({ groups_list: groups });
	render(GroupsManager);
	const row = (await screen.findByText('Home')).closest('tr')!;
	expect(row).toHaveTextContent('House and mortgage');
	expect(row).toHaveTextContent('2');
});

test('adds a group, and shows a duplicate name error beside the name', async () => {
	let added = 0;
	const calls = fakeCore({
		groups_list: groups,
		save_group: () => {
			added += 1;
			if (added > 1) throw { field: 'name', message: 'there is already a group called "Cottage"' };
			return 'grp-new';
		}
	});
	render(GroupsManager);
	await screen.findByText('Home');
	const form = screen.getByRole('form', { name: 'Add a group' });
	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Cottage' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Add group' }));
	await screen.findByText('Home');
	expect(calls).toContainEqual({
		cmd: 'save_group',
		args: { input: { id: '', name: 'Cottage', notes: '' } }
	});

	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Cottage' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Add group' }));
	expect(await within(form).findByRole('alert')).toHaveTextContent('already a group');
});

test('renames a group in place', async () => {
	const calls = fakeCore({ groups_list: groups, save_group: 'grp-home' });
	render(GroupsManager);
	await fireEvent.click(await screen.findByRole('button', { name: 'Rename' }));
	const form = screen.getByRole('form', { name: 'Rename group' });
	await fireEvent.input(within(form).getByLabelText('Name'), { target: { value: 'Main St.' } });
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await screen.findByText('Home');
	expect(calls).toContainEqual({
		cmd: 'save_group',
		args: { input: { id: 'grp-home', name: 'Main St.', notes: 'House and mortgage' } }
	});
});

test('deleting a group in use shows why it was refused', async () => {
	fakeCore({
		groups_list: groups,
		delete_group: () => {
			throw { field: null, message: '2 accounts are still in this group' };
		}
	});
	render(GroupsManager);
	await fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('2 accounts are still in this group');
});
