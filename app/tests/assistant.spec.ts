import { expect, test } from '@playwright/test';
import { dashboardCore } from './dashboardFake';
import { fakeTauri } from './fakes';

// The chat pane (spec 039) with a fake core: the pane stays as the tabs
// change, and shows the reply and what was sent. All data is made up.

const script = `
	const status = (provider) => ({
		provider, api_key: false, claude: 'ready', claude_path: '/opt/example/claude',
		model: 'claude-opus-5-6', models: [], prices_date: '2026-12-26'
	});
	state.provider = null;
	handlers.assistant_status = handlers.assistant_check = () => status(state.provider);
	handlers.assistant_set_provider = (args) => status((state.provider = args.provider));
	handlers.assistant_send = (args) => {
		const emit = args.onEvent.onmessage;
		emit({ kind: 'looking', line: 'net worth' });
		emit({ kind: 'sent', summary: 'Net worth by type, CAD', content: '{"net_worth":"made up"}' });
		emit({ kind: 'text', text: 'Your net worth went up.' });
		emit({ kind: 'done', kept: true });
		return null;
	};
`;

test('the pane keeps its messages and typed text across tabs', async ({ page }) => {
	await fakeTauri(page, {}, dashboardCore + script);
	await page.goto('/dashboard');
	await page.getByRole('button', { name: 'Chat', exact: true }).click();
	const pane = page.getByRole('complementary', { name: 'Chat' });
	await pane.getByRole('button', { name: 'Use Claude plan' }).click();

	const box = pane.getByRole('textbox', { name: 'Message' });
	await box.fill('How am I doing?');
	await box.press('Enter');
	await expect(pane.locator('.reply')).toHaveText('Your net worth went up.');
	await pane.getByText('Sent: 1 lookup').click();
	await expect(pane.getByText('{"net_worth":"made up"}')).toBeVisible();

	await box.fill('And last year?');
	await page.getByRole('link', { name: 'Retirement', exact: true }).click();
	// SvelteKit moves the focus to the body when the navigation ends. Waiting for
	// that keeps it from taking the focus between the key press and what follows.
	await expect(page.locator('body')).toBeFocused();
	await expect(pane.locator('.reply')).toHaveText('Your net worth went up.');
	await expect(box).toHaveValue('And last year?');

	await box.press('Escape');
	await expect(pane).toBeHidden();
	await expect(page.getByRole('button', { name: 'Chat', exact: true })).toBeFocused();
});

test('the pane lies over a narrow window and takes a column in a wide one', async ({
	page
}) => {
	await page.setViewportSize({ width: 1000, height: 700 });
	await fakeTauri(page, {}, dashboardCore + script);
	await page.goto('/dashboard');
	await page.getByRole('button', { name: 'Chat', exact: true }).click();
	const pane = page.getByRole('complementary', { name: 'Chat' });
	await expect(pane).toHaveCSS('position', 'fixed');
	await page.getByRole('button', { name: 'Close chat' }).click();
	await page.setViewportSize({ width: 1400, height: 700 });
	await page.getByRole('button', { name: 'Chat', exact: true }).click();
	await expect(pane).toHaveCSS('position', 'sticky');
});
