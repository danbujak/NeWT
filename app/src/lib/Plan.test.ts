import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test } from 'vitest';
import type { PlanScreen } from './bindings.ts';
import { fakeCore } from './testing.ts';
import Plan from './Plan.svelte';
import PlanDue from './PlanDue.svelte';
import PlanLink from './PlanLink.svelte';

afterEach(() => clearMocks());

const step = {
	when: 'Today',
	due: true,
	account: 'Brokerage',
	what: 'Buy FUND',
	amount: 'US$5,000',
	done_on: null,
	form: {
		id: 'step-1',
		due_on: '2030-06-10',
		or_later: false,
		account_id: 'acc-1',
		what: 'Buy FUND',
		amount: 'US$5,000'
	}
};

const plan: PlanScreen = {
	holds: [
		{
			what: 'AAA',
			until: 'Jun 30',
			account: 'any account',
			reason: 'Sold at a loss',
			left: '20 days left',
			form: { id: 'hold-1', what: 'AAA', until: '2030-06-30', account_id: '', reason: '' }
		}
	],
	ended_holds: [],
	to_do: [step],
	done: [],
	notes: 'Keep this',
	accounts: [{ id: 'acc-1', name: 'Brokerage' }]
};

test('lists the plan and ticks a step off', async () => {
	const calls: unknown[] = [];
	fakeCore({
		plan_screen: () => plan,
		set_plan_step_done: (args: unknown) => {
			calls.push(args);
			return null;
		}
	});
	render(Plan);
	const toDo = await screen.findByRole('region', { name: 'To do' });
	expect(toDo).toHaveTextContent('Buy FUND');
	expect(screen.getByRole('region', { name: "Don't buy" })).toHaveTextContent(
		'Until Jun 30 · any account'
	);
	expect(screen.getByRole('textbox', { name: 'Notes' })).toHaveValue('Keep this');
	await fireEvent.click(within(toDo).getByRole('button', { name: 'Done: Buy FUND' }));
	await waitFor(() => expect(calls).toEqual([{ id: 'step-1', done: true }]));
});

test('adds a step, showing a refusal beside the form', async () => {
	let saved: Record<string, unknown> | null = null;
	fakeCore({
		plan_screen: () => plan,
		save_plan_step: (args: { input: Record<string, unknown> }) => {
			if (!args.input.what) throw { field: 'what', message: 'say what to do' };
			saved = args.input;
			return null;
		}
	});
	render(Plan);
	await screen.findByRole('region', { name: 'To do' });
	await fireEvent.click(screen.getByRole('button', { name: 'Add step' }));
	const form = screen.getByRole('form', { name: 'Add step' });
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	expect(await within(form).findByRole('alert')).toHaveTextContent('say what to do');
	await fireEvent.input(within(form).getByLabelText('What to do'), {
		target: { value: 'Sell FUND' }
	});
	await fireEvent.click(within(form).getByRole('button', { name: 'Save' }));
	await waitFor(() => expect(saved).toMatchObject({ id: '', what: 'Sell FUND' }));
});

test('saves the notes when left, and deletes only after asking', async () => {
	const calls: [string, unknown][] = [];
	fakeCore({
		plan_screen: () => plan,
		save_plan_notes: (args: unknown) => {
			calls.push(['notes', args]);
			return null;
		},
		delete_plan_hold: (args: unknown) => {
			calls.push(['delete', args]);
			return null;
		}
	});
	render(Plan);
	const notes = await screen.findByRole('textbox', { name: 'Notes' });
	await fireEvent.input(notes, { target: { value: 'New note' } });
	await fireEvent.blur(notes);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete AAA' }));
	expect(calls).toEqual([['notes', { notes: 'New note' }]]);
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await waitFor(() => expect(calls[1]).toEqual(['delete', { id: 'hold-1' }]));
});

test('the Dashboard card and the Allocation banner show what is next', async () => {
	fakeCore({ plan_screen: () => plan });
	render(PlanDue);
	render(PlanLink);
	const card = await screen.findByRole('region', { name: 'Due next' });
	expect(card).toHaveTextContent('Buy FUND');
	expect(card).toHaveTextContent('AAA until Jun 30');
	expect(await screen.findByText('1 step to do. Next: Today: Buy FUND')).toBeInTheDocument();
	expect(screen.getByRole('link', { name: 'Action this →' })).toHaveAttribute('href', '/plan');
});

test('edits one row at a time, and deleting that row closes its form', async () => {
	let saved: unknown = null;
	fakeCore({
		plan_screen: () => plan,
		save_plan_step: (args: { input: unknown }) => {
			saved = args.input;
			return null;
		},
		delete_plan_step: () => null
	});
	render(Plan);
	await fireEvent.click(await screen.findByRole('button', { name: 'Edit Buy FUND' }));
	expect(screen.getByRole('button', { name: 'Add step' })).toBeDisabled();
	expect(screen.getByRole('button', { name: 'Edit AAA' })).toBeDisabled();
	await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
	await waitFor(() => expect(saved).toEqual(step.form));

	await fireEvent.click(await screen.findByRole('button', { name: 'Edit Buy FUND' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete Buy FUND' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await waitFor(() => expect(screen.queryByRole('form')).not.toBeInTheDocument());
});

test('puts a done step back', async () => {
	const calls: unknown[] = [];
	fakeCore({
		plan_screen: () => ({ ...plan, to_do: [], done: [{ ...step, done_on: 'Jun 10' }] }),
		set_plan_step_done: (args: unknown) => {
			calls.push(args);
			return null;
		}
	});
	render(Plan);
	await fireEvent.click(await screen.findByRole('button', { name: 'Put back Buy FUND' }));
	await waitFor(() => expect(calls).toEqual([{ id: 'step-1', done: false }]));
});
