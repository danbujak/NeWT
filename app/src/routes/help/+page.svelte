<script lang="ts">
	import { page } from '$app/state';
	import Help from '#lib/Help.svelte';
</script>

<Help topic={page.url.searchParams.get('topic') ?? 'overview'} />
