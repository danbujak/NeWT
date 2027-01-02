<script lang="ts">
	import type { IncomeCharts } from './bindings.ts';
	import { chartHref } from './chartLinks.ts';
	import IncomeCards from './IncomeCards.svelte';

	// The two charts of the Income screen (spec 036).

	let { charts, goto }: { charts: IncomeCharts; goto?: (path: string) => void } = $props();
</script>

<IncomeCards years={charts.years} href={goto && ((key) => chartHref(key, 'all'))} {goto} />
