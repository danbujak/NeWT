// The page's side of the freeze recorder (spec 035): once a second it tells the
// app which screen is shown and whether the page still draws and gets input.
// Counts and times only: never what was typed, clicked or shown.

import { commands } from './bindings.ts';

/** Starts reporting; the returned function stops it. */
export function startFreezeRecorder(route: () => string): () => void {
	let inputs = 0;
	let moves = 0;
	let last = performance.now();
	let asked: number | null = null;
	let frame: number | null = null;

	const input = () => inputs++;
	const move = () => moves++;
	window.addEventListener('pointerdown', input, true);
	window.addEventListener('keydown', input, true);
	window.addEventListener('pointermove', move, true);

	/** One frame a second shows whether the page is drawn, without drawing all the time. */
	function askForFrame() {
		const at = performance.now();
		asked = requestAnimationFrame(() => {
			frame = Math.round(performance.now() - at);
			asked = null;
		});
	}

	function report() {
		const now = performance.now();
		const beat = {
			route: route(),
			visible: document.visibilityState === 'visible',
			focused: document.hasFocus(),
			gap_ms: Math.round(now - last),
			frame_ms: frame,
			inputs,
			moves
		};
		last = now;
		inputs = 0;
		moves = 0;
		frame = null;
		if (asked === null) askForFrame();
		// A report that fails must not disturb the screen.
		try {
			commands.freezeBeat(beat).catch(() => {});
		} catch {
			// Not running inside the desktop app.
		}
	}

	const timer = setInterval(report, 1000);
	// A hidden page's timer slows down, so say at once that it was hidden.
	document.addEventListener('visibilitychange', report);
	window.addEventListener('focus', report);
	window.addEventListener('blur', report);
	askForFrame();

	return () => {
		clearInterval(timer);
		if (asked !== null) cancelAnimationFrame(asked);
		window.removeEventListener('pointerdown', input, true);
		window.removeEventListener('keydown', input, true);
		window.removeEventListener('pointermove', move, true);
		document.removeEventListener('visibilitychange', report);
		window.removeEventListener('focus', report);
		window.removeEventListener('blur', report);
	};
}
