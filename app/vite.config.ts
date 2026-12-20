import { sveltekit } from '@sveltejs/kit/vite';
import adapter from '@sveltejs/adapter-static';
import { svelteTesting } from '@testing-library/svelte/vite';
import { defineConfig } from 'vitest/config';

// The Tauri CLI starts this dev server for `npm run tauri dev` and expects it
// on a fixed port.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
	plugins: [
		sveltekit({
			// Build the UI into plain files in `build/`, which Tauri loads into
			// its window. `index.html` is the fallback for every route, so the
			// app works as a single page with no server behind it.
			adapter: adapter({ fallback: 'index.html' })
		}),
		svelteTesting()
	],
	clearScreen: false,
	server: {
		port: 1420,
		strictPort: true,
		host: host || false,
		watch: { ignored: ['**/src-tauri/**'] }
	},
	test: {
		environment: 'jsdom',
		include: ['src/**/*.test.ts'],
		setupFiles: ['./vitest-setup.ts']
	}
});
