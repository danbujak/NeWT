import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import Milestones from './Milestones.svelte';
import { fakeCore, milestones } from './testing.ts';

afterEach(() => clearMocks());

async function opened(handlers: Parameters<typeof fakeCore>[0]) {
	const calls = fakeCore({ milestones_screen: milestones, ...handlers });
	render(Milestones);
	await fireEvent.click(await screen.findByRole('button', { name: /^Net worth milestones/ }));
	const table = await screen.findByRole('table', { name: 'Net worth milestones' });
	return { calls, table };
}

test('three columns a milestone, with bars on the next one only', async () => {
	const { table } = await opened({});
	const row = within(table).getByRole('row', { name: /Equities 60%/ });
	expect(row).toHaveTextContent('2,400');
	expect(within(row).getAllByRole('img')).toHaveLength(1);
	expect(within(row).getByRole('img', { name: '87% of target, a little under' })).toBeInTheDocument();
	expect(row).toHaveTextContent('13% under');
	expect(screen.getAllByRole('columnheader', { name: 'Off target' })).toHaveLength(1);
	expect(within(table).getByText('$2,500')).toBeInTheDocument();
	expect(within(table).getByText('+$1,500 from Dec 2025')).toBeInTheDocument();
	expect(within(table).getByText('Pay off the car')).toBeInTheDocument();
	expect(within(table).getByRole('row', { name: /US equity/ })).toHaveTextContent('≈ 250');
	expect(screen.getByText('≈ Estimate')).toBeInTheDocument();
	expect(within(table).getByRole('row', { name: /US equity/ })).toHaveTextContent('≈ -50');
	// The target beside an estimated actual is not an estimate.
	expect(within(table).getByRole('row', { name: /US equity/ })).not.toHaveTextContent('≈ 300');
	expect(within(table).getByTitle('Snapshot of 2025-12-01')).toBeInTheDocument();
	expect(screen.getByRole('table', { name: 'Earlier typed targets' })).toHaveTextContent('Bonds');
});

test('being over a milestone target is green', async () => {
	const { table } = await opened({});
	const row = within(table).getByRole('row', { name: /US equity/ });
	const bar = within(row).getByRole('img', { name: '120% of target, over' });
	expect(bar).toHaveClass('over', 'good');
	expect(bar.closest('td')!.previousElementSibling).toHaveClass('up');
});

test('a milestone is added with a date and a net worth', async () => {
	const { calls } = await opened({ save_milestone: null });
	await fireEvent.click(screen.getByRole('button', { name: 'Add milestone' }));
	const form = screen.getByRole('form', { name: 'Add a milestone' });
	const type = (label: string, value: string) =>
		fireEvent.input(within(form).getByLabelText(label), { target: { value } });
	await type('Date', '2028-06-30');
	await type('Net worth', '3,000');
	await fireEvent.submit(form);
	await vi.waitFor(() =>
		expect(calls).toContainEqual({
			cmd: 'save_milestone',
			args: {
				edit: {
					was: '',
					date: '2028-06-30',
					net_worth: '3,000',
					notes: '',
					currency: 'CAD',
					shown_net_worth: ''
				}
			}
		})
	);
});

test('the net worth field keeps its focus when rows come and go', async () => {
	const fewer = { ...milestones, rows: milestones.rows.slice(1) };
	await opened({ preview_milestone: fewer });
	await fireEvent.click(screen.getByRole('button', { name: 'Edit the 2027-12-31 milestone' }));
	const field = screen.getByLabelText('Net worth target, 2027-12-31');
	field.focus();
	await fireEvent.input(field, { target: { value: '' } });
	await vi.waitFor(() => expect(screen.queryByRole('row', { name: /Equities 60%/ })).toBeNull());
	expect(document.activeElement).toBe(field);
});

test('editing previews what is typed, and deleting warns about typed targets', async () => {
	const { calls } = await opened({ preview_milestone: milestones, delete_milestone: null });
	await fireEvent.click(screen.getByRole('button', { name: 'Edit the 2025-12-31 milestone' }));
	await fireEvent.input(screen.getByLabelText('Net worth target, 2025-12-31'), {
		target: { value: '1,200' }
	});
	await vi.waitFor(() => expect(calls.map((c) => c.cmd)).toContain('preview_milestone'));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete the 2025-12-31 milestone' }));
	expect(screen.getByText('Delete this milestone and its typed targets?')).toBeInTheDocument();
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() =>
		expect(calls).toContainEqual({ cmd: 'delete_milestone', args: { date: '2025-12-31' } })
	);
});
