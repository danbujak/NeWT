/**
 * The Accounts list's update mode (spec 026). It lives outside the component so
 * it survives a visit to an account's entry form: the list comes back still
 * updating, with what was typed. Nothing here is stored in the database, and a
 * full reload (switching or restoring a database) starts it afresh.
 */
export const updateMode = $state<{
	on: boolean;
	/** Counts sessions, so a save that answers after Done leaves the next one alone. */
	session: number;
	/**
	 * What was typed, by account ID, with the stored amount it was typed over
	 * and the account's name, for a list that no longer shows it.
	 */
	typed: Record<string, { value: string; base: string; name: string }>;
	/** Accounts accepted or cancelled in this session, by account ID. */
	closed: Record<string, true>;
}>({ on: false, session: 0, typed: {}, closed: {} });

export function startUpdate() {
	endUpdate();
	updateMode.on = true;
}

export function endUpdate() {
	updateMode.on = false;
	updateMode.session += 1;
	updateMode.typed = {};
	updateMode.closed = {};
}
