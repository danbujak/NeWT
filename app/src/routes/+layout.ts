// The app has no server: every page is rendered in the Tauri window, and the
// static build's `index.html` is the entry point for every route.
import { redirect } from '@sveltejs/kit';
import { setTypeColours } from '#lib/api.ts';
import { commands } from '#lib/bindings.ts';

export const ssr = false;

// Spec 025: with no database open, every route but the start screen sends you
// there; with one open, the start screen sends you to the dashboard.
export async function load({ url }) {
	// The last database is still opening: show that, and ask nothing that
	// would have to wait for it.
	const starting = await commands.startupMessage();
	if (starting !== null) return { starting, info: null };
	const info = await commands.databaseInfo();
	if (!info.open && url.pathname !== '/') redirect(307, '/');
	if (info.open && url.pathname === '/') redirect(307, '/dashboard');
	// Loaded on every page change, so a new or renamed type has its colour.
	// Without them the screens still work, in the neutral colour.
	if (info.open) setTypeColours(await commands.typeColours().catch(() => []));
	return { starting: null, info };
}
