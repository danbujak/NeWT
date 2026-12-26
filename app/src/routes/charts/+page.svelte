<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import Charts from '#lib/Charts.svelte';
</script>

<Charts
	{goto}
	show={page.url.searchParams.get('chart')}
	showRange={page.url.searchParams.get('range')}
/>
