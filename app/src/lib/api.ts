// Small helpers shared by the screens. No business rules live here: every
// check and every amount comes from the core (newt-core) through the Tauri
// commands in bindings.ts.

import type { ScreenError } from './bindings.ts';

/**
 * The currency "your share" amounts are shown in on the account screens. The
 * dashboard has its own CAD / USD switch, remembered on this computer (spec
 * 011); the other screens stay in CAD.
 */
export const DISPLAY_CURRENCY = 'CAD';

/** A failed command's error as a ScreenError, whatever was thrown. */
export function screenError(error: unknown): ScreenError {
	if (error && typeof error === 'object' && 'message' in error) {
		const e = error as { field?: unknown; message: unknown };
		return {
			field: typeof e.field === 'string' ? e.field : null,
			message: String(e.message)
		};
	}
	return { field: null, message: String(error) };
}

/**
 * Field errors for a form: the error goes under its field's name, or under ''
 * when it is about the whole form.
 */
export function fieldErrors(error: unknown): Record<string, string> {
	const e = screenError(error);
	return { [e.field ?? '']: e.message };
}

/** The colour of an account type (a CSS variable), as in the mockups. */
export function typeColor(typeName: string | null | undefined): string {
	switch (typeName) {
		case 'Cash':
			return 'var(--s-cash)';
		case 'Investment':
			return 'var(--s-inv)';
		case 'Property':
			return 'var(--s-oth)';
		case 'Vehicle':
			return 'var(--s-veh)';
		case 'Mortgage':
		case 'Loan':
		case 'Line of credit':
			return 'var(--s-debt)';
		case 'Credit card':
			return 'var(--s-cc)';
		default:
			return 'var(--line)';
	}
}

/** "cash" → "Cash". */
export function kindLabel(kind: string): string {
	return kind.charAt(0).toUpperCase() + kind.slice(1);
}

/**
 * Starts the app over on the dashboard. Used after another database is
 * opened, so no screen keeps showing the old one's numbers (spec 021).
 */
export function reloadApp() {
	window.location.assign('/dashboard');
}
