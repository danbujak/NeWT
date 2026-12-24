<script lang="ts">
	import type { IncomeCharts } from './bindings.ts';
	import {
		growthBars,
		growthSourceOption,
		incomeByYearOption,
		incomeLines
	} from './charts.ts';
	import Chart from './Chart.svelte';

	// The headline figures and the two charts of the Income screen (spec 036).

	let { charts }: { charts: IncomeCharts } = $props();

	const cards = $derived(
		[
			{ title: 'Income by year', lines: incomeLines, option: incomeByYearOption },
			{ title: 'Where net worth growth came from', lines: growthBars, option: growthSourceOption }
		].filter((card) => charts.years.some((y) => card.lines.some((line) => y[line.key])))
	);
</script>

{#if charts.tiles.length > 0}
	<div class="tiles">
		{#each charts.tiles as tile (tile.label)}
			<div class="tile" role="group" aria-label={tile.label}>
				<span>{tile.label}, {charts.tile_year}</span>
				<strong class={{ neg: tile.value.text.startsWith('-') }}
					>{tile.value.text.replace(/^(-?)/, '$1$')}</strong
				>
			</div>
		{/each}
	</div>
{/if}

{#if cards.length > 0}
	<div class="charts">
		{#each cards as card (card.title)}
			<section class="card" aria-label={card.title}>
				<h2>{card.title}</h2>
				<ul class="key">
					{#each card.lines as line (line.key)}
						<li><i style="background:var({line.color})"></i>{line.name}</li>
					{/each}
				</ul>
				<Chart label={card.title} option={(resolve) => card.option(charts.years, resolve)} />
			</section>
		{/each}
	</div>
{/if}

<style>
	.tiles,
	.charts {
		display: grid;
		gap: 16px;
		margin-bottom: 16px;
	}
	.tiles {
		grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
	}
	.charts {
		grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
	}
	.card {
		margin: 0;
		min-width: 0;
	}
	.tile {
		background: var(--panel);
		border-radius: 12px;
		padding: 12px 16px;
	}
	.tile span {
		color: var(--ink2);
		font-size: 14px;
	}
	.tile strong {
		display: block;
		font-size: 26px;
	}
	.neg {
		color: var(--down);
	}
	h2 {
		margin: 0 0 8px;
		font-size: 17px;
	}
	.key {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin: 0;
		padding: 0;
		list-style: none;
		color: var(--ink2);
		font-size: 14px;
	}
	.key i {
		display: inline-block;
		width: 10px;
		height: 10px;
		border-radius: 3px;
		margin-right: 5px;
	}
</style>
