<script lang="ts">
	import type { SnapshotRow } from './bindings.ts';
	import Chart from './Chart.svelte';
	import { growthOption, type GrowthMetric } from './charts.ts';

	// One growth figure at each snapshot, above the Snapshots table (spec 014).

	let { rows, currency }: { rows: SnapshotRow[]; currency: string } = $props();

	const metrics: [GrowthMetric, string][] = [
		['avg_monthly', 'Avg monthly'],
		['yoy_change', 'YoY'],
		['yoy', 'YoY %'],
		['avg_monthly_2y', '2-yr avg monthly'],
		['current_monthly', 'Current monthly']
	];
	let metric = $state<GrowthMetric>('yoy');

	const label = $derived(metrics.find(([key]) => key === metric)![1]);
	// Oldest first; the rows are newest first.
	const points = $derived(
		rows
			.toReversed()
			.flatMap((row) => {
				const figure = row.growth[metric];
				if (!figure) return [];
				return 'value' in figure
					? [{ date: row.date, value: figure.value, text: figure.text }]
					: [{ date: row.date, value: figure.amount, text: `${figure.text} ${currency}` }];
			})
	);
</script>

<div class="card">
	<div class="top">
		<h2>Growth</h2>
		<div class="seg" role="group" aria-label="Growth figure">
			{#each metrics as [key, name] (key)}
				<button type="button" aria-pressed={metric === key} onclick={() => (metric = key)}
					>{name}</button
				>
			{/each}
		</div>
	</div>
	{#if points.length > 0}
		<Chart
			option={(r) => growthOption(label, points, metric === 'yoy', r)}
			label="{label} at each snapshot"
			height={200}
		/>
	{:else}
		<p class="muted">Not enough history</p>
	{/if}
</div>
