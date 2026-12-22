import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { clearMocks } from '@tauri-apps/api/mocks';
import { afterEach, expect, test, vi } from 'vitest';
import PasteHoldings from './PasteHoldings.svelte';
import { fakeCore, pasteApplied, pasteLine, pasteReview } from './testing.ts';
import type { PasteReview } from './bindings.ts';

afterEach(() => clearMocks());

function setup(review: PasteReview = pasteReview) {
	const calls = fakeCore({
		holdings_paste_prompt: 'THE PROMPT',
		read_pasted_holdings: review,
		apply_pasted_holdings: pasteApplied
	});
	const onfilled = vi.fn();
	const oncancel = vi.fn();
	render(PasteHoldings, {
		accountId: 'acc-broker',
		current: [{ security_id: 'sec-cad', value: '50', quantity: '' }],
		date: '2026-12-20',
		onfilled,
		oncancel
	});
	return { calls, onfilled, oncancel };
}

async function read(text = '{"newt_holdings":1}') {
	await fireEvent.input(screen.getByLabelText('Pasted holdings'), { target: { value: text } });
	await fireEvent.click(screen.getByRole('button', { name: 'Read it' }));
	await screen.findByRole('button', { name: 'Fill the holdings' });
}

test('copying the prompt puts the core text on the clipboard', async () => {
	const writeText = vi.fn().mockResolvedValue(undefined);
	Object.assign(navigator, { clipboard: { writeText } });
	setup();
	await fireEvent.click(screen.getByRole('button', { name: 'Copy the prompt' }));
	await waitFor(() => expect(writeText).toHaveBeenCalledWith('THE PROMPT'));
});

test('when the clipboard is blocked the prompt is shown to copy by hand', async () => {
	Object.assign(navigator, {
		clipboard: { writeText: vi.fn().mockRejectedValue(new Error('blocked')) }
	});
	setup();
	await fireEvent.click(screen.getByRole('button', { name: 'Copy the prompt' }));
	expect(await screen.findByDisplayValue('THE PROMPT')).toHaveAttribute('readonly');
});

test('reading shows the review, and Fill waits for a class on each new security', async () => {
	const { calls, onfilled } = setup();
	await read();
	const asked = calls.find((c) => c.cmd === 'read_pasted_holdings')!.args;
	expect(asked.text).toBe('{"newt_holdings":1}');
	expect(asked.date).toBe('2026-12-20');
	expect(screen.getByText('Matched')).toBeInTheDocument();
	expect(screen.getByText('New')).toBeInTheDocument();
	expect(screen.getByText(/Not in the paste: CAD cash \(50.00 CAD\) will be removed/)).toBeInTheDocument();
	expect(screen.getByText(/The paste is dated 2026-12-15/)).toBeInTheDocument();
	expect(screen.queryByText(/Statement total/)).toBeNull(); // only a screen with a Statement total shows it
	const fill = screen.getByRole('button', { name: 'Fill the holdings' });
	expect(fill).toBeDisabled();

	await fireEvent.change(screen.getByLabelText('Class for line 2'), { target: { value: 'cls-cash' } });
	expect(fill).toBeEnabled();
	await fireEvent.click(fill);
	await waitFor(() => expect(onfilled).toHaveBeenCalledWith(pasteApplied));
	const sent = calls.find((c) => c.cmd === 'apply_pasted_holdings')!.args.input as {
		choices: { position: number; class_id: string }[];
	};
	expect(sent.choices).toEqual([{ position: 2, security_id: '', class_id: 'cls-cash' }]);
});

test('a suggested class is pre-selected but a choose line needs a pick', async () => {
	const review: PasteReview = {
		...pasteReview,
		lines: [
			pasteLine({ position: 1, status: 'new', security_id: null, class_id: 'cls-us', class_label: 'x' }),
			pasteLine({
				position: 2,
				status: 'choose',
				security_id: null,
				candidates: [
					{ id: 's1', label: 'EXB · B (CAD) · TSX', currency: 'CAD', kind: 'invested' },
					{ id: 's2', label: 'EXB · B (CAD) · NYSE', currency: 'CAD', kind: 'invested' }
				]
			})
		]
	};
	setup(review);
	await read();
	expect(screen.getByLabelText('Class for line 1')).toHaveValue('cls-us');
	const fill = screen.getByRole('button', { name: 'Fill the holdings' });
	expect(fill).toBeDisabled();
	await fireEvent.change(screen.getByLabelText('Which security is line 2'), { target: { value: 's2' } });
	expect(fill).toBeEnabled();
});

test('a problem line disables Fill and shows its message', async () => {
	setup({
		...pasteReview,
		lines: [pasteLine({ position: 1, status: 'problem', message: 'This line has no value.' })],
		can_fill: false
	});
	await read();
	expect(screen.getByText('This line has no value.')).toBeInTheDocument();
	expect(screen.getByRole('button', { name: 'Fill the holdings' })).toBeDisabled();
});

test('a paste the core cannot read shows its message and stays on step 1', async () => {
	setup({ ...pasteReview, lines: [], problems: ['No holdings were found in the paste.'], can_fill: false });
	await fireEvent.input(screen.getByLabelText('Pasted holdings'), { target: { value: 'x' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Read it' }));
	expect(await screen.findByRole('alert')).toHaveTextContent('No holdings were found');
	expect(screen.getByLabelText('Pasted holdings')).toBeInTheDocument();
});

test('Cancel changes nothing and writes nothing', async () => {
	const { calls, onfilled, oncancel } = setup();
	await read();
	await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
	expect(oncancel).toHaveBeenCalled();
	expect(onfilled).not.toHaveBeenCalled();
	expect(calls.some((c) => c.cmd === 'apply_pasted_holdings')).toBe(false);
});
