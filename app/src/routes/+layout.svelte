<script lang="ts">
	import '../app.css';
	import { page } from '$app/state';
	import Sidebar from '#lib/Sidebar.svelte';
	import DatabaseBanner from '#lib/DatabaseBanner.svelte';

	let { children } = $props();
</script>

<DatabaseBanner />
<div class="app">
	<Sidebar path={page.url.pathname} />
	<main>
		{@render children()}
	</main>
</div>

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
</style>
