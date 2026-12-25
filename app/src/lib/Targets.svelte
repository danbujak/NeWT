<script lang="ts">
	import Milestones from './Milestones.svelte';
	import SeriesPanel from './SeriesPanel.svelte';

	// The Targets screen: the milestones (spec 037) and the series (spec 033),
	// each a section. Those with a table start closed.

	let { adding = false }: { adding?: boolean } = $props();

	let series = $state<SeriesPanel>();
</script>

<div class="top">
	<h1>Targets</h1>
	<button class="btn" type="button" onclick={() => series?.add()}>+ Add series</button>
</div>

<Milestones />
<SeriesPanel bind:this={series} {adding} />
