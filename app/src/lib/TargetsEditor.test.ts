import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import type { TargetEditor, TargetsCheck } from './bindings.ts';
import { allocationScreen, fakeCore } from './testing.ts';
import Allocation from './Allocation.svelte';

afterEach(() => clearMocks());

const okCheck: TargetsCheck = {
	groups: [
		{ label: 'Top level', total_text: '100.0%', ok: true, problem: null },
		{ label: 'Within Equities', total_text: '100.0%', ok: true, problem: null }
	],
	row_errors: [],
	ok: true
};
const badCheck: TargetsCheck = {
	groups: [
		{
			label: 'Top level',
			total_text: '90.0%',
			ok: false,
			problem: 'The top-level targets add up to 90.0%, not 100%.'
		}
	],
	row_errors: [],
	ok: false
};

function editor(over: Partial<TargetEditor> = {}): TargetEditor {
	return {
		effective_on: '2026-12-20',
		editing_id: null,
		notes: null,
		classes: [
			{ class_id: 'eq', name: 'Equities', depth: 0, percent: '75' },
			{ class_id: 'us', name: 'US equity', depth: 1, percent: '100' },
			{ class_id: 'cash', name: 'Cash', depth: 0, percent: '25' }
		],
		check: okCheck,
		...over
	};
}

function setup(over: Record<string, unknown> = {}) {
	return fakeCore({
		dashboard_currency: 'CAD',
		allocation_screen: allocationScreen,
		target_editor: () => editor(),
		check_targets: okCheck,
		save_targets: 'set-new',
		...over
	});
}

async function open() {
	render(Allocation);
	await fireEvent.click(await screen.findByRole('button', { name: 'Set targets' }));
	return screen.findByRole('form', { name: 'Set targets' });
}

test('opens prefilled with the totals marked OK and an add title', async () => {
	setup();
	await open();
	expect(screen.getByRole('heading', { name: 'Set targets' })).toBeInTheDocument();
	expect(screen.getByLabelText('Equities')).toHaveValue('75');
	expect(screen.getByLabelText('US equity')).toHaveValue('100');
	expect(screen.getByLabelText('Effective from')).toHaveValue('2026-12-20');
	const totals = screen.getByRole('list', { name: 'Totals' });
	expect(totals).toHaveTextContent('Top level: 100.0% of net worth');
	expect(totals).toHaveTextContent('Within Equities: 100.0%');
	expect(totals).toHaveTextContent('OK');
});

test('typing asks the core for totals and shows "must be 100%"', async () => {
	const calls = setup({ check_targets: badCheck });
	await open();
	await fireEvent.input(screen.getByLabelText('Cash'), { target: { value: '15' } });
	await waitFor(() =>
		expect(screen.getByRole('list', { name: 'Totals' })).toHaveTextContent('add up to 90.0%')
	);
	const sent = calls.filter((c) => c.cmd === 'check_targets').at(-1)!.args as {
		input: { shares: { class_id: string; percent: string }[] };
	};
	expect(sent.input.shares.find((s) => s.class_id === 'cash')!.percent).toBe('15');
});

test('an exact date edits that set: the title says so', async () => {
	setup({
		target_editor: (args: Record<string, unknown>) =>
			args.effectiveOn === '2026-01-01'
				? editor({ effective_on: '2026-01-01', editing_id: 'set-2', notes: 'Plan A' })
				: editor()
	});
	await open();
	await fireEvent.input(screen.getByLabelText('Effective from'), {
		target: { value: '2026-01-01' }
	});
	await fireEvent.change(screen.getByLabelText('Effective from'));
	expect(
		await screen.findByRole('heading', { name: 'Edit the targets of 2026-01-01' })
	).toBeInTheDocument();
	expect(screen.getByLabelText('Note')).toHaveValue('Plan A');
});

test('a core refusal shows against the form and keeps it open', async () => {
	setup({
		save_targets: () => {
			throw {
				field: 'shares',
				message: 'The top-level targets add up to 90.0%, not 100%.'
			};
		}
	});
	await open();
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('add up to 90.0%');
	expect(screen.getByRole('form', { name: 'Set targets' })).toBeInTheDocument();
});

test('a field error on a class shows beside it', async () => {
	setup({
		save_targets: () => {
			throw { field: 'shares.cash', message: 'Use a number from 0 to 100.' };
		}
	});
	await open();
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('Use a number from 0 to 100.');
});

test('save sends the percents as text, closes the panel and reloads the table', async () => {
	const calls = setup();
	await open();
	await fireEvent.input(screen.getByLabelText('Note'), { target: { value: 'More cash' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await waitFor(() =>
		expect(screen.queryByRole('form', { name: 'Set targets' })).not.toBeInTheDocument()
	);
	const save = calls.find((c) => c.cmd === 'save_targets')!.args as {
		input: { effective_on: string; notes: string; shares: { percent: string }[] };
	};
	expect(save.input.effective_on).toBe('2026-12-20');
	expect(save.input.notes).toBe('More cash');
	expect(save.input.shares.map((s) => s.percent)).toEqual(['75', '100', '25']);
	expect(calls.filter((c) => c.cmd === 'allocation_screen').length).toBeGreaterThan(1);
});

test('cancel closes the panel without saving', async () => {
	const calls = setup();
	await open();
	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(screen.queryByRole('form', { name: 'Set targets' })).not.toBeInTheDocument();
	expect(calls.some((c) => c.cmd === 'save_targets')).toBe(false);
	vi.restoreAllMocks();
});

test('Edit on a history row reloads the panel even when it is already open', async () => {
	const withSets = {
		...allocationScreen,
		targets: { effective_on: '2026-01-01', notes: null },
		target_sets: [
			{
				id: 'set-2',
				effective_on: '2026-01-01',
				notes: null,
				summary: 'Equities 75%, Cash 25%',
				in_force_today: true
			}
		]
	};
	const calls = setup({
		allocation_screen: withSets,
		target_editor: (args: Record<string, unknown>) =>
			args.effectiveOn === '2026-01-01'
				? editor({ effective_on: '2026-01-01', editing_id: 'set-2' })
				: editor()
	});
	await open();
	await fireEvent.click(screen.getByRole('button', { name: 'Edit the targets of 2026-01-01' }));
	expect(
		await screen.findByRole('heading', { name: 'Edit the targets of 2026-01-01' })
	).toBeInTheDocument();
	expect(calls.filter((c) => c.cmd === 'target_editor')).toHaveLength(2);
});

test('Save is off while a new date is loading', async () => {
	let release: (e: TargetEditor) => void = () => {};
	const calls = setup({
		target_editor: (args: Record<string, unknown>) =>
			args.effectiveOn === '2026-01-01'
				? new Promise<TargetEditor>((r) => (release = r))
				: editor()
	});
	await open();
	await fireEvent.input(screen.getByLabelText('Effective from'), {
		target: { value: '2026-01-01' }
	});
	await fireEvent.change(screen.getByLabelText('Effective from'));
	expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
	release(editor({ effective_on: '2026-01-01', editing_id: 'set-2' }));
	await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
	expect(calls.some((c) => c.cmd === 'save_targets')).toBe(false);
});
