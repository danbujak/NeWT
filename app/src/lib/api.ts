// Small helpers shared by the screens. No business rules live here: every
// check and every amount comes from the core (newt-core) through the Tauri
// commands in bindings.ts.

import type { ScreenError } from './bindings.ts';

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

/** Each account type's place in the palette, as the core gave it. */
let typeColours = new Map<string, number>();

export function setTypeColours(colours: { name: string; colour: number }[]) {
	typeColours = new Map(colours.map((c) => [c.name, c.colour]));
}

/** The colour of an account type (a CSS variable), the same wherever the type is named. */
export function typeColor(typeName: string | null | undefined): string {
	const colour = typeColours.get(typeName ?? '');
	return colour === undefined ? 'var(--line)' : `var(--s-type-${colour + 1})`;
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

/**
 * The accounts list narrowed to one type (spec 007). `lessLoans` adds the loans
 * the dashboard takes off that type.
 */
export function accountsOfType(typeName: string, lessLoans = false): string {
	return `/accounts?type=${encodeURIComponent(typeName)}${lessLoans ? '&loans=1' : ''}`;
}
