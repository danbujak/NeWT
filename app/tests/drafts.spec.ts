import { expect, test } from '@playwright/test';
import { dashboardCore } from './dashboardFake';
import { fakeTauri } from './fakes';

// The chat's draft card (spec 039) with a fake core. All data is made up.

const script = `
	const money = (text) => ({ amount: text.replace(/,/g, ''), currency: 'CAD', text });
	const status = { provider: 'plan', api_key: false, claude: 'ready', claude_path: '/opt/example/claude',
		model: 'claude-opus-5-6', models: [], prices_date: '2026-12-26' };
	handlers.assistant_status = handlers.assistant_check = () => status;
	const base = { date: '2026-11-30', date_missing: false, current_date: '2026-10-31', replaces: [],
		holdings: false, lines: [], removed: [], note: '', blocked: null };
	const line = (position, label, value, status) => ({ position, status, label, candidates: [], kind: 'invested',
		symbol: '', exchange: '', name: label, currency: 'CAD', value: money(value), class_label: 'Equities',
		class_id: 'c1', message: '', combined: 1 });
	const rows = [
		{ ...base, account_id: 'acc-1', account_name: 'Example Chequing', current: [money('4,000.00')],
			drafted: [money('5,250.00')], change: money('+1,250.00') },
		{ ...base, account_id: 'acc-2', account_name: 'Example Brokerage', current: [money('20,000.00')],
			drafted: [money('21,500.00')], change: money('+1,500.00'), holdings: true,
			lines: [line(1, 'EXA · Example Index Fund (CAD)', '18,000.00', 'matched'),
				line(2, 'EXB · Example Bond Fund (CAD)', '3,500.00', 'new')],
			removed: [{ label: 'EXC · Example Old Fund (CAD)', value: money('2,000.00') }],
			note: 'Statement total 21,500.00 CAD' }
	];
	const card = (state_) => ({ id: 1, state: state_, rows, notes: [],
		class_choices: [{ value: 'c1', label: 'Fixed income' }] });
	handlers.assistant_send = (args) => {
		const emit = args.onEvent.onmessage;
		emit({ kind: 'text', text: 'I drafted two balances from what you pasted. Check them and press OK.' });
		emit({ kind: 'drafts', card: card('open') });
		emit({ kind: 'done', kept: true });
		return null;
	};
	handlers.assistant_save_drafts = () => card('saved');
	handlers.assistant_undo_drafts = () => card('undone');
	handlers.assistant_draft_form = () => ({ paste: null, form: {
		input: { id: '', account_id: 'acc-1', date: '2026-11-30', ownership: '100', notes: '',
			balances: [{ kind: 'cash', currency: 'CAD', amount: '5250' }], holdings: [] },
		account_name: 'Example Chequing', account_currency: 'CAD', mode: 'balance', can_use_holdings: false,
		holdings_first: false, tracks_holdings: false, security_choices: [], default_balances: [], currencies: ['CAD', 'USD'] } });
	handlers.account_detail = () => ({ id: 'acc-1', name: 'Example Chequing', institution: 'Example Bank', type_name: 'Cash',
		category: 'asset', tax_treatment: null, group: null, currency: 'CAD', default_ownership_percent: '100', credit_limit: null,
		number_hint: null, opened_on: null, closed_on: null, notes: null, display_currency: 'CAD', today: '2026-12-20',
		missing_rates: [], asset_class: null, holdings_classed: false, beneficiaries: [], entries: [] });
	handlers.account_chart = () => ({ currency: 'CAD', owed: false, has_book_value: false, points: [] });
`;

async function ask(page: import('@playwright/test').Page) {
	await fakeTauri(page, {}, dashboardCore + script);
	await page.goto('/dashboard');
	await page.getByRole('button', { name: 'Chat', exact: true }).click();
	const box = page.getByRole('textbox', { name: 'Message' });
	await box.fill('Chequing is 5,250 and here is my brokerage statement');
	await box.press('Enter');
	return page.getByRole('region', { name: 'Drafted entries' });
}

test('OK saves the card and Undo takes it back', async ({ page }) => {
	const card = await ask(page);
	await card.getByRole('button', { name: 'OK', exact: true }).click();
	await card.getByRole('button', { name: 'Undo' }).click();
	await expect(card.getByText('Undone')).toBeVisible();
});

test('Edit opens the account entry form with the drafted figure', async ({ page }) => {
	const card = await ask(page);
	await card.getByRole('button', { name: 'Edit Example Chequing, 2026-11-30' }).click();
	await expect(page).toHaveURL(/accounts\/acc-1/);
	await expect(page.getByRole('textbox', { name: 'Balance (CAD)' })).toHaveValue('5250');
	await expect(card.getByRole('checkbox').first()).not.toBeChecked();
});

test('Edit on a holdings draft starts at the review step of Paste holdings', async ({
	page
}) => {
	await fakeTauri(
		page,
		{},
		dashboardCore +
			script +
			`
	const draftForm = handlers.assistant_draft_form;
	handlers.assistant_draft_form = () => ({ ...draftForm(), paste: '{"made":"up"}' });
	handlers.read_pasted_holdings = ({ text }) => ({ lines: [{ position: 1, status: 'matched', label: 'EXA · Example Index Fund (CAD)',
		candidates: [], kind: 'invested', symbol: 'EXA', exchange: '', name: 'Example', currency: 'CAD', value: null,
		class_label: 'Equities', message: text, combined: 1 }], as_of_note: '', statement_total: null, statement_total_note: '',
		removed: [], problems: [], class_choices: [], can_fill: true });
`
	);
	await page.goto('/dashboard');
	await page.getByRole('button', { name: 'Chat', exact: true }).click();
	const box = page.getByRole('textbox', { name: 'Message' });
	await box.fill('Here is my statement');
	await box.press('Enter');
	await page.getByRole('button', { name: 'Edit Example Chequing, 2026-11-30' }).click();
	const review = page.getByRole('group', { name: 'Paste holdings' });
	await expect(review.getByText('EXA · Example Index Fund (CAD)')).toBeVisible();
	await expect(review.getByRole('button', { name: 'Accept' })).toBeEnabled();
});

test('holdings typed from a draft never take over the entry of another date', async ({
	page
}) => {
	await fakeTauri(
		page,
		{},
		dashboardCore +
			script +
			`
	const draftForm = handlers.assistant_draft_form;
	handlers.assistant_draft_form = () => {
		const draft = draftForm();
		draft.form.can_use_holdings = true;
		return draft;
	};
	// Today's entry, which the draft of another date must not touch.
	handlers.entry_form_from_update = () => ({ ...draftForm().form, input: { ...draftForm().form.input, id: 'today', date: '2026-12-20' } });
	handlers.holdings_preview = () => ({ balances: [], summary: '', note: '' });
	handlers.statement_check = () => ({ state: 'none', difference: null, message: '', total: null, totals_by_currency: [] });
	handlers.save_entry = ({ input }) => { window.saved = input; return 'new'; };
`
	);
	await page.goto('/dashboard');
	await page.getByRole('button', { name: 'Chat', exact: true }).click();
	const box = page.getByRole('textbox', { name: 'Message' });
	await box.fill('Chequing is 5,250');
	await box.press('Enter');
	await page.getByRole('button', { name: 'Edit Example Chequing, 2026-11-30' }).click();
	await page.getByRole('button', { name: 'Use holdings instead' }).click();
	await page.getByRole('button', { name: 'Manual input' }).click();
	await page.getByRole('button', { name: 'Save entry' }).click();
	await expect
		.poll(() => page.evaluate(() => (window as unknown as { saved?: { id: string } }).saved?.id))
		.toBe('');
});
