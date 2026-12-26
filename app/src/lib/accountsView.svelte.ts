import type { AccountSort, Grouping } from './bindings.ts';

/**
 * How the Accounts list is shown (spec 007). It lives outside the component so
 * a visit to an account brings the same list back. Nothing here is stored.
 */
export const accountsView = $state<{
	grouping: Grouping;
	/** Set when a column heading was clicked: one flat list, not grouped. */
	sort: AccountSort | null;
}>({ grouping: 'type_institution', sort: null });

export function resetAccountsView() {
	accountsView.grouping = 'type_institution';
	accountsView.sort = null;
}
