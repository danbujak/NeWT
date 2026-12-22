// What NeWT is doing while the screen can't be used (spec 025, "While NeWT is
// busy"). `BusyOverlay` shows the message.
export const busy = $state<{ message: string | null }>({ message: null });

/** Runs `action` with `message` showing and the screen blocked. */
export async function withBusy<T>(message: string, action: () => Promise<T>): Promise<T> {
	busy.message = message;
	try {
		return await action();
	} finally {
		busy.message = null;
	}
}
