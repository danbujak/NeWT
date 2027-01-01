import { untrack } from 'svelte';

/**
 * Says that stored data changed from outside the screen being shown: the
 * Snapshots screen's Record snapshot panel (spec 010) records check-ins and entries
 * while any screen is open, and that screen has to load again.
 */
const changes = $state({ count: 0 });

export function dataChanged() {
	changes.count += 1;
}

/** Calls `reload` on each later change. Call it while a component is set up. */
export function onDataChanged(reload: () => unknown) {
	let seen = changes.count;
	$effect(() => {
		if (changes.count === seen) return;
		seen = changes.count;
		untrack(reload);
	});
}

/** The account whose entry form is open: Mark the rest unchanged leaves it alone. */
export const openEntryForm = $state<{ accountId: string | null }>({ accountId: null });

/** The display currency was switched (spec 032); the panel is beside the switch. */
const currency = $state({ count: 0 });

export function currencyPicked() {
	currency.count += 1;
}

/** Calls `reload` on each later switch. Call it while a component is set up. */
export function onCurrencyPicked(reload: () => unknown) {
	let seen = currency.count;
	$effect(() => {
		if (currency.count === seen) return;
		seen = currency.count;
		untrack(reload);
	});
}
