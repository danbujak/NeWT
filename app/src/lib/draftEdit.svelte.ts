import type { DraftForm } from './bindings.ts';

/**
 * A draft row the user chose to Edit on the chat's card (spec 039), waiting
 * for its account's screen to open the entry form with it.
 */
export const draftEdit = $state<{ pending: { accountId: string; draft: DraftForm } | null }>({
	pending: null
});
