import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for spec 019 part A: add an asset class and a security on the
// Securities and asset classes screen, give an account a class, and see the
// sentence under it change. The core is faked with small stateful lists; all
// data is made up.
const core = `
state.classes = [{ id: 'c-eq', name: 'Equities' }, { id: 'c-cash', name: 'Cash' }];
state.securities = [];
state.account = { id: 'acc-1', name: 'Example Brokerage', institution: 'Example Broker', type_id: 't-inv',
  tax_treatment_id: '', group_id: '', currency: 'CAD', default_ownership: '100', credit_limit: '', number_hint: '',
  opened_on: '', notes: '', asset_class_id: '', classify_by_holdings: true, cost_basis: null };
const pairs = (list) => list.map((c) => ({ value: c.id, label: c.name }));
handlers.securities_screen = () => ({
  classes: state.classes.map((c, i) => ({ id: c.id, name: c.name, parent_id: '', depth: 0, used_by: 'Nothing',
    first: i === 0, last: i === state.classes.length - 1, has_children: false })),
  securities: state.securities,
  kinds: [{ value: 'invested', label: 'Investment' }, { value: 'cash_like', label: 'Cash-like (counts as cash)' }, { value: 'currency', label: 'Cash' }],
  class_choices: pairs(state.classes), parent_choices: pairs(state.classes), cash_class_id: 'c-cash'
});
handlers.save_asset_class = ({ input }) => {
  if (state.classes.some((c) => c.name.toLowerCase() === input.name.toLowerCase()))
    throw { field: 'name', message: '"' + input.name + '" is already an asset class' };
  state.classes.push({ id: 'c-' + input.name, name: input.name });
  return 'c-' + input.name;
};
handlers.save_security = ({ input }) => {
  const cls = state.classes.find((c) => c.id === input.class_id);
  state.securities.push({ id: 's1', symbol: input.symbol, exchange: input.exchange, name: input.name, kind: input.kind,
    kind_label: 'Investment', currency: input.currency, class_id: input.class_id, class_label: cls.name, notes: '',
    holding_count: 0, locked: false, locked_note: '' });
  return 's1';
};
handlers.account_form = () => ({ ...state.account });
handlers.form_choices = () => ({ types: [{ id: 't-inv', name: 'Investment', category: 'asset', default_class_label: '' }],
  tax_treatments: [], groups: [], currencies: ['CAD', 'USD'], part_kinds: ['cash', 'invested', 'other'], classes: pairs(state.classes) });
handlers.classification_note = ({ input }) => input.asset_class_id
  ? 'Counts in ' + state.classes.find((c) => c.id === input.asset_class_id).name + '.'
  : 'No class: entries show as Unclassified.';
handlers.account_detail = () => { throw new Error('not needed'); };
`;

test('add a class and a security, then give an account a class', async ({ page }) => {
	await fakeTauri(page, {}, core);
	await page.goto('/settings/securities');
	await expect(
		page.getByRole('heading', { name: 'Securities and asset classes' })
	).toBeVisible();

	const addClass = page.getByRole('form', { name: 'Add a class' });
	await addClass.getByLabel('Name').fill('Gold');
	await addClass.getByRole('button', { name: 'Add class' }).click();
	await expect(page.getByRole('cell', { name: 'Gold', exact: true })).toBeVisible();
	await addClass.getByLabel('Name').fill('gold');
	await addClass.getByRole('button', { name: 'Add class' }).click();
	await expect(addClass.getByRole('alert')).toContainText('already an asset class');

	const add = page.getByRole('form', { name: 'Add a security' });
	await add.getByLabel('Symbol (optional)').fill('EXA');
	await add.getByLabel('Name').fill('Example fund');
	await add.getByLabel('Currency').fill('CAD');
	await add.getByLabel('Class').selectOption({ label: 'Equities' });
	await add.getByRole('button', { name: 'Add security' }).click();
	await expect(page.getByRole('row', { name: /Example fund/ })).toContainText('Equities');

	await page.goto('/accounts/acc-1/edit');
	const form = page.getByRole('form', { name: 'Edit account' });
	await expect(form.getByTestId('classification-note')).toHaveText(
		'No class: entries show as Unclassified.'
	);
	await form.getByLabel('Asset class').selectOption({ label: 'Equities' });
	await expect(form.getByTestId('classification-note')).toHaveText('Counts in Equities.');
});
