import { expect, test } from '@playwright/test';
import { dashboardCore as core } from './dashboardFake';
import { fakeTauri } from './fakes';

// The plan (spec 044): the Dashboard card and the sidebar lead to it.
const plan = `
handlers.plan_screen = () => ({ holds: [], ended_holds: [], done: [], notes: '', accounts: [],
  to_do: [{ when: 'Today', due: true, account: 'Brokerage', what: 'Buy FUND', amount: 'All', done_on: null,
    form: { id: 's', due_on: '2026-12-20', or_later: false, account_id: '', what: 'Buy FUND', amount: 'All' } }] });
`;

test('the Dashboard shows what is due and opens the plan', async ({ page }) => {
	await fakeTauri(page, {}, core + plan);
	await page.goto('/dashboard');
	await expect(page.getByRole('region', { name: 'Due next' })).toContainText('Buy FUND');
	await page.getByRole('link', { name: 'Open plan' }).click();
	await expect(page.getByRole('heading', { name: 'Plan', exact: true })).toBeVisible();
	await expect(page.getByRole('link', { name: 'Plan', exact: true })).toHaveAttribute(
		'aria-current',
		'page'
	);
});
