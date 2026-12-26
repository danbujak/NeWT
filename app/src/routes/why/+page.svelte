<script lang="ts">
	import { page } from '$app/state';
	import Why from '#lib/Why.svelte';
</script>

<Why from={page.url.searchParams.get('from')} to={page.url.searchParams.get('to')} />
