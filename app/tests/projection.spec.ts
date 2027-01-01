import { expect, test } from '@playwright/test';
import { fakeTauri } from './fakes';

// Flow test for Projection (spec 030), against the built UI with faked
// commands, made-up data and the real ECharts.
const core = `
state.series = [];
state.saved = { target: '', saving: '', growth: '6', birth_year: '' };
state.off = [];
const amount = (text) => ({ amount: text.replace(/,/g, ''), currency: 'CAD', text });
const at = (date, text) => ({ date, value: amount(text) });
handlers.projection_screen = ({ typed }) => {
  const input = typed || state.saved;
  return {
    display_currency: 'CAD', input, today_value: amount('1,000.00'), note: null,
    reach_saving: input.target ? '2040' : null, reach_coast: input.target ? '2050' : null,
    chart: {
      from: '2021-12-23', to: '2031-12-23',
      birth_year: 1990, legend: [{ key: 'actual', name: 'Actual', shown: !state.off.includes('actual'), color: null }]
        .concat(state.series.map((s) => ({ key: s.id, name: s.name, shown: true, color: 4 }))),
      series: state.series.map((s) => ({ name: s.name, color: 4,
        points: s.points.map((p) => ({ date: p.date, value: amount(p.value), typed: true })) })),
      actual: [at('2025-12-31', '900.00'), at('2026-12-23', '1,000.00')],
      saving: [at('2026-12-23', '1,000.00'), at('2027-12-23', '1,200.00')],
      coast: [at('2026-12-23', '1,000.00'), at('2027-12-23', '1,060.00')],
      trend: [at('2026-12-23', '1,000.00'), at('2027-12-23', '1,100.00')],
      goals: [], target: input.target ? amount(input.target) : null, top: '6000', target_above: false
    }
  };
};
handlers.series_screen = () => ({ display_currency: 'CAD', note: null,
  series: state.series.map((s) => ({ id: s.id, name: s.name, summary: '1 typed point', color: 4, form: s,
    rows: s.points.map((p) => ({ date: p.date, value: amount(p.value) })) })) });
handlers.milestones_screen = () => ({ currency: 'CAD', missing_rate: null, has_targets: false, columns: [], rows: [], earlier: null });
handlers.income_screen = () => ({ currency: 'CAD', columns: [], rows: [], charts: { years: [] } });
handlers.charts_screen = () => ({ has_entries: false, chart: null, hover_values: true, notes: [] });
handlers.show_line = ({ key, shown }) => { state.off = shown ? state.off.filter((k) => k !== key) : [...state.off, key]; return null; };
handlers.save_series = ({ input }) => {
  state.series = [{ ...input, id: 's1', points: input.points.map((p, i) => ({ ...p, id: 'p' + i })) }];
  return null;
};
handlers.save_projection = ({ input }) => { state.saved = input; return null; };
`;

test('type a target on Charts and see when it is reached', async ({ page }) => {
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Charts' }).click();
	await expect(page).toHaveURL(/\/charts$/);
	await expect(page.getByText('Type a target').first()).toBeVisible();

	await page.getByLabel('Target', { exact: true }).fill('5000');
	await expect(page.getByText('2040', { exact: true })).toBeVisible();
	await page.getByLabel('Target', { exact: true }).press('Enter');

	await expect(
		page.getByRole('img', { name: 'Net worth by year, actual and projected' }).locator('svg')
	).toBeVisible();

	await page.getByRole('link', { name: 'Targets' }).click();
	await page.getByRole('link', { name: 'Charts' }).click();
	await expect(page.getByLabel('Target', { exact: true })).toHaveValue('5000');
	expect(errors).toEqual([]);
});

test('add a series from Charts and find it on Targets and in the legend', async ({ page }) => {
	const errors: string[] = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await fakeTauri(page, {}, core);
	await page.goto('/dashboard');
	await page.getByRole('link', { name: 'Charts' }).click();
	await page.getByRole('button', { name: '+ Add series' }).click();
	await expect(page).toHaveURL(/\/targets(\?add=1)?$/);

	const form = page.getByRole('form', { name: 'New series' });
	await form.getByLabel('Name').fill('Baseline');
	await form.getByLabel('Date', { exact: true }).fill('2025-01-01');
	await form.getByLabel('Value (CAD)').fill('2000');
	await form.getByRole('button', { name: 'Save' }).click();
	const section = page.getByRole('region', { name: 'Baseline' });
	await section.getByRole('button', { name: /Baseline/ }).click();
	await expect(section.getByRole('cell', { name: '2025-01-01' })).toBeVisible();

	await page.getByRole('link', { name: 'Charts' }).click();
	await expect(page.getByRole('button', { name: 'Baseline' })).toHaveAttribute('aria-pressed', 'true');
	await page.getByRole('button', { name: 'Actual' }).click();
	await expect(page.getByRole('button', { name: 'Actual' })).toHaveAttribute('aria-pressed', 'false');
	expect(errors).toEqual([]);
});

test('the chart can be dragged ahead past its years', async ({ page }) => {
	// Two answers, as the core gives them: the picked years and the most.
	await fakeTauri(
		page,
		{},
		core +
			`const near = handlers.projection_screen;
handlers.projection_screen = (args) => {
  const s = near(args);
  if (args.range === '20') Object.assign(s.chart, { from: '2006-12-23', to: '2046-12-23' });
  return s;
};`
	);
	await page.goto('/charts');
	const chart = page.getByRole('img', { name: 'Net worth by year, actual and projected' });
	await expect(chart.locator('svg')).toBeVisible();
	const later = chart.getByText('2040', { exact: true });
	await expect(later).toHaveCount(0);
	await chart.scrollIntoViewIfNeeded();
	const box = (await chart.boundingBox())!;
	for (let i = 0; i < 2; i++) {
		await page.mouse.move(box.x + box.width - 50, box.y + 100);
		await page.mouse.down();
		await page.mouse.move(box.x + 50, box.y + 100, { steps: 10 });
		await page.mouse.up();
	}
	await expect(later).toBeVisible();
});
