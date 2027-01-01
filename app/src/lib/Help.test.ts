import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import Help from './Help.svelte';
import { helpTopicFor, helpTopics } from './help.ts';

// Every screen in the sidebar (spec 046).
const screens = [
	'dashboard', 'accounts', 'allocation', 'plan', 'targets', 'charts',
	'retirement', 'income', 'snapshots', 'history', 'settings'
];

describe('Help', () => {
	it('has the overview and then one topic per screen, in sidebar order', () => {
		expect(helpTopics.map((t) => t.id)).toEqual(['overview', ...screens]);
	});

	it('opens at the screen you came from', () => {
		for (const id of screens) expect(helpTopicFor(`/${id}`)).toBe(id);
		expect(helpTopicFor('/accounts/abc/edit')).toBe('accounts');
		expect(helpTopicFor('/settings/lists')).toBe('settings');
		expect(helpTopicFor('/groups')).toBe('accounts');
		expect(helpTopicFor('/why')).toBe('dashboard');
		expect(helpTopicFor('/help')).toBe('overview');
		expect(helpTopicFor('/')).toBe('overview');
	});

	it('shows one topic and links to its screen', () => {
		render(Help, { topic: 'income' });
		expect(screen.getByRole('heading', { level: 2, name: 'Income' })).toBeTruthy();
		expect(screen.getByRole('link', { name: 'Go to Income' }).getAttribute('href')).toBe('/income');
		expect(screen.getByRole('link', { name: 'Income' }).getAttribute('aria-current')).toBe('page');
	});

	it('falls back to the overview for an unknown topic', () => {
		render(Help, { topic: 'nothing' });
		expect(screen.getByRole('heading', { level: 2, name: 'Overview' })).toBeTruthy();
		expect(screen.queryByRole('link', { name: /^Go to/ })).toBeNull();
	});
});
