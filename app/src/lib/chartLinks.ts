// Links from a dashboard chart to the same chart on the Charts screen
// (specs 011 and 030).

/** The key of the net worth chart; the other charts use their card's key. */
export const NET_WORTH = 'net-worth';

/** The Charts screen, at the chart `key`, over `range`. */
export function chartHref(key: string, range: string): string {
	return `/charts?${new URLSearchParams({ chart: key, range })}`;
}

/** Follows a click on a chart card, unless it was on something of its own. */
export function followClick(e: MouseEvent, go: () => void) {
	// A link navigates by itself; the table and its switch stay where they are.
	if (!(e.target as Element).closest('a, button, input, label, details')) go();
}
