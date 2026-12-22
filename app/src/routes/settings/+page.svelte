<script lang="ts">
	import Settings from '#lib/Settings.svelte';
	import Databases from '#lib/Databases.svelte';
	import { refreshDatabase } from '#lib/databaseInfo.svelte.ts';
	import { screenError } from '#lib/api.ts';

	const info = refreshDatabase();
</script>

{#await info}
	<Settings />
{:then info}
	<Databases {info} />
	<Settings />
{:catch error}
	<Settings />
	<p class="alert" role="alert">{screenError(error).message}</p>
{/await}
