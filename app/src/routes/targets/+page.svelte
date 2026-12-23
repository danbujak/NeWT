<script lang="ts">
	import { onMount } from 'svelte';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import Targets from '#lib/Targets.svelte';

	const adding = page.url.searchParams.has('add');
	const openMilestones = page.url.searchParams.get('open') === 'milestones';

	// Used once: going back here or reloading doesn't open a blank form again.
	onMount(() => {
		if (adding) setTimeout(() => replaceState('/targets', {}));
	});
</script>

<Targets {adding} {openMilestones} />
