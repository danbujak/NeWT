import { redirect } from '@sveltejs/kit';

// The app opens on the dashboard (spec 011).
export function load() {
	redirect(307, '/dashboard');
}
