<script lang="ts">
	import type { IncomeCharts } from './bindings.ts';
	import { chartHref } from './chartLinks.ts';
	import IncomeCards from './IncomeCards.svelte';

	// The summary card and the two charts of the Income screen (spec 036).

	let { charts, goto }: { charts: IncomeCharts; goto?: (path: string) => void } = $props();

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

<IncomeCards years={charts.years} href={goto && ((key) => chartHref(key, 'all'))} {goto} />

<style>
	.summary {
		margin: 0 0 16px;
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
</style>
