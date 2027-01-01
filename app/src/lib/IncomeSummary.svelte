<script lang="ts">
	import type { IncomeChartYear, IncomeScreen } from './bindings.ts';

	// The card at the top of the Income screen (spec 036): the one place a year,
	// or an entry of it, is picked, with that year's four figures.

	let {
		screen,
		picked,
		disabled = false,
		typedTotals = false,
		onpick
	}: {
		screen: IncomeScreen;
		/** An entry's ID, `y:2030` for a year without one, or `typed`. */
		picked: string;
		disabled?: boolean;
		/** Whether to offer the typed totals, while editing. */
		typedTotals?: boolean;
		onpick: (value: string) => void;
	} = $props();

	const metrics = [
		{ key: 'gross', label: 'Gross income' },
		{ key: 'take_home', label: 'Take home' },
		{ key: 'savings_growth', label: 'Savings growth' },
		{ key: 'investment_growth', label: 'Investment growth' }
	] as const;

	const options = $derived(yearOptions(screen));
	const year = $derived(options.find((o) => o.value === picked)?.year);
	// The typed totals are for every year: the figures stay on the one before.
	let last = $state<number | undefined>(undefined);
	$effect(() => {
		if (year !== undefined) last = year;
	});
	const figures = $derived(screen.charts.years.find((y) => y.year === (year ?? last)));
	/** A part of a year is picked, so the figures cover more than it. */
	const part = $derived(options.find((o) => o.value === picked)?.part ?? false);
	const text = (key: (typeof metrics)[number]['key'], shown: IncomeChartYear | undefined) =>
		shown?.[key]?.text;
</script>

<script lang="ts" module>
	export interface YearOption {
		value: string;
		label: string;
		year: number;
		/** One of several entries of a year, beside the year's own. */
		part: boolean;
	}

	/** Every year with figures or an entry, newest first. A year is one choice,
	 * standing for its main entry; any others follow it by name. */
	export function yearOptions(screen: IncomeScreen): YearOption[] {
		const years = new Set([
			...screen.charts.years.map((y) => y.year),
			...screen.columns.map((c) => c.year),
			...screen.entries.map((e) => e.year)
		]);
		return [...years]
			.sort((a, b) => b - a)
			.flatMap((year) => {
				const own = screen.entries.filter((e) => e.year === year);
				const main =
					screen.columns.find((c) => c.year === year)?.section ?? own[own.length - 1]?.id;
				const soFar = screen.columns.find((c) => c.year === year)?.so_far;
				return [
					{
						value: main ?? `y:${year}`,
						label: `${year}${soFar ? ' so far' : ''}`,
						year,
						part: false
					},
					...own
						.filter((e) => e.id !== main)
						.map((e) => ({ value: e.id, label: e.name, year, part: true }))
				];
			});
	}
</script>

<section class="card summary" aria-label="Year summary">
	<div class="pick">
		<select
			aria-label="Shown year"
			value={picked}
			{disabled}
			onchange={(event) => onpick(event.currentTarget.value)}
		>
			{#each options as o (o.value)}
				<option value={o.value}>{o.label}</option>
			{/each}
			{#if typedTotals}<option value="typed">Typed totals</option>{/if}
		</select>
		{#if part}<span class="muted">Figures are for all of {year}.</span>{/if}
	</div>
	<dl>
		{#each metrics as metric (metric.key)}
			<div>
				<dt>{metric.label}</dt>
				<dd class={{ neg: text(metric.key, figures)?.startsWith('-') }}>
					{text(metric.key, figures)?.replace(/^(-?)/, '$1$') ?? '—'}
				</dd>
			</div>
		{/each}
	</dl>
</section>

<style>
	.summary {
		margin: 0 0 16px;
	}
	.pick {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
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
