import { untrack } from 'svelte';

/**
 * Counts the forms holding input that isn't saved, so Quit asks first
 * (spec 025). Separate from the currency hold, which only some of them need.
 */
export const unsavedHold = $state({ count: 0 });

/** Counts a form while `unsaved` is true. Call it while a component is set up. */
export function holdUnsaved(unsaved: () => boolean) {
	$effect(() => {
		if (!unsaved()) return;
		untrack(() => (unsavedHold.count += 1));
		return () => untrack(() => (unsavedHold.count -= 1));
	});
}
