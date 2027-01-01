import { openEntryForm } from './dataChanged.svelte.ts';
import { updateMode } from './updateMode.svelte.ts';

/**
 * Accounts with an amount typed on the Accounts list and not accepted (spec
 * 026), and the one whose entry form is open. Mark the rest unchanged leaves
 * them alone.
 */
export function unacceptedAccounts(): string[] {
	return [
		...Object.entries(updateMode.typed)
			.filter(([id, t]) => !updateMode.closed[id] && t.value.trim() !== t.base)
			.map(([id]) => id),
		...(openEntryForm.accountId ? [openEntryForm.accountId] : [])
	];
}
