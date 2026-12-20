import { redirect } from '@sveltejs/kit';

// The app opens on the accounts list until the dashboard exists (spec 011).
export function load() {
	redirect(307, '/accounts');
}
