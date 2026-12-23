import { untrack } from 'svelte';

/**
 * A form holding typed amounts keeps the currency switch still (spec 032), so
 * the figures in its boxes and the ones around them stay in one currency.
 */
export const currencyHold = $state({ count: 0 });

/** Holds the switch while `editing` is true. Call it while a component is set up. */
export function holdCurrency(editing: () => boolean) {
	$effect(() => {
		if (!editing()) return;
		untrack(() => (currencyHold.count += 1));
		return () => untrack(() => (currencyHold.count -= 1));
	});
}
