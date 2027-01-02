<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { IncomeDiagram } from './bindings.ts';
	import { moneyFlowOption, type FlowShow } from './charts.ts';
	import Chart from './Chart.svelte';

	// The money-flow diagrams of one section (spec 036). The core returns the
	// boxes and bands; ECharts draws them.

	let {
		name,
		flow,
		rental,
		show,
		tools
	}: {
		name: string;
		flow: IncomeDiagram | null;
		rental: IncomeDiagram | null;
		show: FlowShow;
		/** Controls at the top right of the first diagram. */
		tools?: Snippet;
	} = $props();

	const cards = $derived(
		[
			{ title: `Where ${name}'s money came from and went`, diagram: flow },
			{ title: 'Rental', diagram: rental }
		].filter((card): card is { title: string; diagram: IncomeDiagram } => card.diagram !== null)
	);

	/** Tall enough for the column with the most boxes. */
	function height(diagram: IncomeDiagram): number {
		const columns: Record<number, number> = {};
		for (const box of diagram.boxes) columns[box.column] = (columns[box.column] ?? 0) + 1;
		return Math.max(220, Math.max(...Object.values(columns)) * 40);
	}
</script>

{#each cards as card, i (card.title)}
	<section class="card" aria-label={card.title}>
		<div class="head">
			<h2>{card.title}</h2>
			{#if i === 0}{@render tools?.()}{/if}
		</div>
		<div class="scroll">
			<div class="wide">
				<Chart
					label={card.title}
					height={height(card.diagram)}
					option={(resolve) => moneyFlowOption(card.diagram, resolve, show)}
				/>
			</div>
		</div>
	</section>
{/each}

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: 12px;
		margin-bottom: 8px;
	}
	h2 {
		margin: 0;
		font-size: 17px;
	}
	.scroll {
		overflow-x: auto;
	}
	/* Narrower than this, the names run into each other. */
	.wide {
		min-width: 800px;
	}
</style>
