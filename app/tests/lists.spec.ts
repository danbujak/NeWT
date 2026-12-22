import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for the Lists screen (spec 013): open it from Settings, add a
// type, rename it, move it up and delete it. The core is faked with a small
// stateful list; all data is made up.
const core = `
state.types = [
  { id: 't1', name: 'Cash', category: 'asset', default_part_kind: 'cash', account_count: 1 },
  { id: 't2', name: 'Investment', category: 'asset', default_part_kind: 'invested', account_count: 0 }
];
const choices = (pairs) => pairs.map(([value, label]) => ({ value, label }));
handlers.lists_screen = () => ({
  types: state.types.map((t, i) => ({ ...t, first: i === 0, last: i === state.types.length - 1 })),
  tax_treatments: [],
  categories: choices([['asset', 'Asset'], ['liability', 'Liability']]),
  part_kinds: choices([['cash', 'Cash'], ['invested', 'Invested'], ['other', 'Other']]),
  tax_classes: choices([['taxable', 'Taxable']])
});
handlers.type_colours = () => state.types.map((t, i) => ({ name: t.name, colour: i }));
handlers.save_account_type = ({ input }) => {
  const old = state.types.find((t) => t.id === input.id);
  if (old) Object.assign(old, input);
  else state.types.push({ ...input, id: 't' + (state.types.length + 1), account_count: 0 });
  return input.id || 'new';
};
handlers.move_account_type = ({ id, direction }) => {
  const i = state.types.findIndex((t) => t.id === id);
  const j = direction === 'up' ? i - 1 : i + 1;
  [state.types[i], state.types[j]] = [state.types[j], state.types[i]];
};
handlers.delete_account_type = ({ id }) => { state.types = state.types.filter((t) => t.id !== id); };
`;

test('add, rename, move and delete a type', async ({ page }) => {
	await fakeTauri(
		page,
		{
			settings_screen: {
				backup_folder: '/data/backups',
				folder_is_default: true,
				last_backup: null,
				last_error: null
			},
			suggested_paths: { backup: '/data/backups/b.sqlite', json: 'e.json' }
		},
		core
	);
	await page.goto('/settings');
	await page.getByRole('link', { name: 'Edit lists' }).click();
	// Cash has the first colour of the palette (teal, in light mode).
	const swatch = page.getByRole('row', { name: /Cash/ }).first().locator('.swatch');
	await expect(swatch).toHaveCSS('background-color', 'rgb(0, 184, 148)');
	await expect(
		page.getByRole('heading', { name: 'Account types and tax treatments' })
	).toBeVisible();

	const rows = page.locator('table').first().locator('tbody tr');
	await expect(rows).toHaveCount(2);

	const add = page.getByRole('form', { name: 'Add a type' });
	await add.getByLabel('Name').fill('Test type');
	await add.getByRole('button', { name: 'Add type' }).click();
	await expect(rows).toHaveCount(3);
	await expect(rows.nth(2)).toContainText('Test type');

	await page.getByRole('button', { name: 'Edit Test type' }).click();
	const edit = page.getByRole('form', { name: 'Edit type' });
	await edit.getByLabel('Name').fill('Example type');
	await edit.getByRole('button', { name: 'Save' }).click();
	await expect(rows.nth(2)).toContainText('Example type');

	await page.getByRole('button', { name: 'Move Example type up' }).click();
	await expect(rows.nth(1)).toContainText('Example type');

	await page.getByRole('button', { name: 'Delete Example type' }).click();
	await page.getByRole('button', { name: 'Delete', exact: true }).click();
	await expect(rows).toHaveCount(2);
	await expect(page.getByText('Example type')).toHaveCount(0);
});
