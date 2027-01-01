import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import BankChange from './BankChange.svelte';
import type { IncomeBank } from './bindings.ts';

const bank: IncomeBank = {
	form: { change: '', change_currency: 'CAD', refund: '', refund_currency: 'CAD' },
	rows: [{ label: 'Bank and card balances went up', text: '850', percent: '85%' }],
	note: null,
	basis: 'From balances dated 2029-12-31 to 2030-12-31.',
	accounts: []
};

describe('BankChange', () => {
	it('shows the working and saves the typed figures against what was shown', async () => {
		let sent: unknown = null;
		let saved = false;
		mockIPC((command, args) => {
			if (command === 'save_income_bank') sent = args;
		});
		render(BankChange, { section: 's1', bank, onsaved: () => void (saved = true) });
		expect(screen.getByText('$850')).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: 'Type the figures' }));
		await fireEvent.input(screen.getByLabelText("Last year's refund received ($)"), {
			target: { value: '300' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

		await waitFor(() => expect(saved).toBe(true));
		expect(sent).toEqual({
			section: 's1',
			bank: { ...bank.form, refund: '300' },
			shown: bank.form
		});
	});

	it('writes no dollar figure unless amounts are shown', async () => {
		const drawn = render(BankChange, { section: 's1', bank, show: 'percent', onsaved: () => {} });
		expect(screen.getByText('85%')).toBeTruthy();
		expect(drawn.container.textContent).not.toContain('850');
		expect(screen.queryByRole('button', { name: 'Type the figures' })).toBeNull();

		await drawn.rerender({ show: 'hidden' });
		expect(screen.queryByText('Bank and card balances went up')).toBeNull();
	});
});
