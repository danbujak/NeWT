<script lang="ts">
	import Goals from './Goals.svelte';
	import SeriesPanel from './SeriesPanel.svelte';

	// The Targets screen: the milestones (spec 029) and the series (spec 033),
	// each a section. Those with a table start closed.

	let {
		adding = false,
		openMilestones = false
	}: { adding?: boolean; openMilestones?: boolean } = $props();

	let series = $state<SeriesPanel>();
</script>

<div class="top">
	<h1>Targets</h1>
	<button class="btn" type="button" onclick={() => series?.add()}>+ Add series</button>
</div>

<Goals open={openMilestones} />
<SeriesPanel bind:this={series} {adding} />
