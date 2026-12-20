<script lang="ts">
	import { commands } from '#lib/bindings.ts';

	// Ask the core for its version through the `app_version` Tauri command.
	const version = commands.appVersion();
</script>

<main>
	<h1>NeWT</h1>
	{#await version}
		<p>Loading…</p>
	{:then value}
		<p>Version {value}</p>
	{:catch error}
		<p role="alert">Could not reach the core: {String(error)}</p>
	{/await}
</main>

<style>
	main {
		font-family: system-ui, sans-serif;
		padding: 2rem;
	}
</style>
