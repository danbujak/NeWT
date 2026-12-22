<script lang="ts">
	import '../app.css';
	import { page } from '$app/state';
	import Sidebar from '#lib/Sidebar.svelte';
	import { database } from '#lib/databaseInfo.svelte.ts';
	import { getCurrentWindow } from '@tauri-apps/api/window';

	let { data, children } = $props();

	// The sidebar and window title follow the open database (spec 025).
	$effect(() => {
		database.info = data.info;
	});
	$effect(() => {
		const info = database.info;
		const title = info?.open ? `${info.name} - NeWT` : 'NeWT';
		document.title = title;
		try {
			getCurrentWindow()
				.setTitle(title)
				.catch(() => {});
		} catch {
			// Not running inside the desktop app (tests, browser): nothing to set.
		}
	});
</script>

{#if data.info.open}
	<div class="app">
		<Sidebar path={page.url.pathname} />
		<main>
			{@render children()}
		</main>
	</div>
{:else}
	<main class="start">
		{@render children()}
	</main>
{/if}

<style>
	.app {
		display: grid;
		grid-template-columns: 220px minmax(0, 1fr);
		min-height: 100vh;
	}
	main {
		padding: 28px clamp(16px, 3vw, 40px) 80px;
		max-width: 1240px;
		width: 100%;
	}
	main.start {
		margin: 0 auto;
	}
</style>
