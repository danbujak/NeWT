<script lang="ts">
	import { page } from '$app/state';
	import Targets from '#lib/Targets.svelte';
</script>

<Targets
	adding={page.url.searchParams.has('add')}
	openMilestones={page.url.searchParams.get('open') === 'milestones'}
/>
