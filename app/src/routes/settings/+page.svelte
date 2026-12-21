<script lang="ts">
	import Settings from '#lib/Settings.svelte';
	import Databases from '#lib/Databases.svelte';
	import { commands } from '#lib/bindings.ts';
	import { screenError } from '#lib/api.ts';

	const info = commands.databaseInfo();
</script>

{#await info}
	<Settings inSample={false} />
{:then info}
	<Settings inSample={info.kind === 'sample'} />
	<Databases {info} />
{:catch error}
	<Settings inSample={false} />
	<p class="alert" role="alert">{screenError(error).message}</p>
{/await}
