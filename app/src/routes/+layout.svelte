<script lang="ts">
	import '../app.css';
	import { untrack } from 'svelte';
	import { invalidateAll } from '$app/navigation';
	import { page } from '$app/state';
	import BusyOverlay from '#lib/BusyOverlay.svelte';
	import { busy } from '#lib/busy.svelte.ts';
	import { commands } from '#lib/bindings.ts';
	import Sidebar from '#lib/Sidebar.svelte';
	import { database } from '#lib/databaseInfo.svelte.ts';
	import { startFreezeRecorder } from '#lib/freezeRecorder.ts';
	import { getCurrentWindow } from '@tauri-apps/api/window';

	let { data, children } = $props();

	// Spec 035. The route's pattern, so no ID is ever written down.
	$effect(() => untrack(() => startFreezeRecorder(() => page.route.id ?? '?')));

	// Once the start has finished, load the page for real.
	$effect(() => {
		if (data.starting === null) return;
		const timer = setInterval(async () => {
			if ((await commands.startupMessage()) === null) {
				clearInterval(timer);
				await invalidateAll();
			}
		}, 200);
		return () => clearInterval(timer);
	});

	// The sidebar and window title follow the open database (spec 025).
	$effect(() => {
		if (data.info) database.info = data.info;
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

{#if data.starting !== null}
	<BusyOverlay message={data.starting} />
{:else}
	<!-- `inert` stops the keyboard too while something is running. -->
	<div inert={busy.message !== null}>
		{#if data.info?.open}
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
	</div>
	{#if busy.message !== null}
		<BusyOverlay message={busy.message} />
	{/if}
{/if}

<style>
	.app {
		display: grid;
		grid-template-columns: 220px minmax(0, 1fr);
		min-height: 100vh;
	}
	main {
		padding: 28px clamp(16px, 3vw, 40px) 80px;
		width: 100%;
	}
	main.start {
		margin: 0 auto;
	}
</style>
