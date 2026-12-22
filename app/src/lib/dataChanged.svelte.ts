import { untrack } from 'svelte';

/**
 * Says that stored data changed from outside the screen being shown: the
 * sidebar's Record snapshot panel (spec 010) records check-ins and entries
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
