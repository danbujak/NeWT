import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { dashboardCore } from './dashboardFake';
import { fakeTauri } from './fakes';

// The app window's Content Security Policy (spec 003). The test server sends no
// headers of its own, so this adds the policy from `tauri.conf.json` to each
// page, allowing the page's own inline script by its hash as Tauri does.
const conf = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
const policy: string = conf.app.security.csp;

async function sendPolicy(page: Page) {
	await page.route('**/*', async (route) => {
		if (route.request().resourceType() !== 'document') return route.fallback();
		const response = await route.fetch();
		const body = await response.text();
		const hashes = [...body.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(
			([, code]) => `'sha256-${createHash('sha256').update(code).digest('base64')}'`
		);
		const csp = policy.replace("script-src 'self'", ["script-src 'self'", ...hashes].join(' '));
		await route.fulfill({
			response,
			body,
			headers: { ...response.headers(), 'content-security-policy': csp }
		});
	});
}

test('the dashboard and its charts stay within the policy', async ({ page }) => {
	await sendPolicy(page);
	await fakeTauri(page, {}, dashboardCore);
	await page.addInitScript(() => {
		const blocked: string[] = [];
		(window as unknown as { blocked: string[] }).blocked = blocked;
		document.addEventListener('securitypolicyviolation', (event) => {
			blocked.push(`${event.effectiveDirective} ${event.blockedURI}`);
		});
	});
	await page.goto('/');
	await expect(page.getByRole('link', { name: 'Dashboard' })).toBeVisible();
	const chart = page.getByRole('img', { name: 'Assets by type' }).locator('svg');
	await expect(chart).toBeVisible();
	// Point at the ring, not the hole in its middle, so a tooltip shows.
	const box = (await chart.boundingBox())!;
	await chart.hover({ position: { x: box.width / 2 + box.height * 0.38, y: box.height / 2 } });
	await expect(page.getByText('Property: 450,000.00 CAD (100%)')).toBeVisible();

	// A request to another site is what the policy is there to stop.
	const refused = await page.evaluate(() =>
		fetch('https://example.com/').then(
			() => false,
			() => true
		)
	);
	expect(refused).toBe(true);
	await expect
		.poll(() => page.evaluate(() => (window as unknown as { blocked: string[] }).blocked))
		.toEqual(['connect-src https://example.com/']);
});
