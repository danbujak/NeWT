<script lang="ts">
	import type { IncomeCharts } from './bindings.ts';
	import {
		growthBars,
		growthSourceOption,
		incomeByYearOption,
		incomeLines
	} from './charts.ts';
	import Chart from './Chart.svelte';

	// The summary card and the two charts of the Income screen (spec 036).

	let { charts }: { charts: IncomeCharts } = $props();

	const metrics = [
		{ key: 'gross', label: 'Gross income' },
		{ key: 'take_home', label: 'Take home' },
		{ key: 'savings_growth', label: 'Savings growth' },
		{ key: 'investment_growth', label: 'Investment growth' }
	] as const;

	/** Newest first: the years with something to summarise. */
	const summaries = $derived(
		charts.years.filter((y) => metrics.some((m) => y[m.key])).reverse()
	);
	let picked = $state<number | null>(null);
	const summary = $derived(
		summaries.find((y) => y.year === picked) ??
			summaries.find((y) => y.year === charts.summary_year) ??
			summaries[0]
	);

	const cards = $derived(
		[
			{ title: 'Income by year', lines: incomeLines, option: incomeByYearOption },
			{ title: 'Where net worth growth came from', lines: growthBars, option: growthSourceOption }
		].filter((card) => charts.years.some((y) => card.lines.some((line) => y[line.key])))
	);
</script>

{#if summary}
	<section class="card summary" aria-label="Year summary">
		<select
			aria-label="Summary year"
			value={summary.year}
			onchange={(event) => (picked = Number(event.currentTarget.value))}
		>
			{#each summaries as y (y.year)}
				<option value={y.year}>{y.year}{y.so_far ? ' so far' : ''}</option>
			{/each}
		</select>
		<dl>
			{#each metrics as metric (metric.key)}
				<div>
					<dt>{metric.label}</dt>
					<dd class={{ neg: summary[metric.key]?.text.startsWith('-') }}>
						{summary[metric.key]?.text.replace(/^(-?)/, '$1$') ?? '—'}
					</dd>
				</div>
			{/each}
		</dl>
	</section>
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
	.charts {
		display: grid;
		gap: 16px;
		margin-bottom: 16px;
		grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
	}
	.card {
		margin: 0;
		min-width: 0;
	}
	.summary {
		margin-bottom: 16px;
	}
	dl {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
		row-gap: 14px;
		margin: 14px 0 0 -16px;
		overflow: hidden;
	}
	/* Each divider sits just left of its figure, so a row's first is clipped. */
	dl div {
		margin-left: -1px;
		padding: 0 16px;
		border-left: 1px solid var(--line);
	}
	dt {
		color: var(--ink2);
		font-size: 14px;
	}
	dd {
		margin: 4px 0 0;
		font-size: 30px;
		font-weight: 600;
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
